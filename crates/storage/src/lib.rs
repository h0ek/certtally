pub mod app_data;
#[cfg(target_os = "linux")]
pub mod appimage_replace;
pub mod catalogue_trust;
mod records;
pub mod release_trust;
pub mod templates;
#[cfg(windows)]
pub mod windows_replace;
pub mod workspace_lifecycle;
mod workspaces;
pub use records::{ActivityRecord, CategoryRecord, CertificationRecord};
pub use workspaces::{WorkspaceProfile, WorkspaceSummary};

mod activity_details;
mod certification_details;
pub mod renewal;

use rusqlite::{params, Connection, TransactionBehavior};
use std::error::Error;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub mod claims;
pub mod cpe;

pub mod credential_routes;
pub mod requirements;

pub mod backups;
pub mod evidence;
pub mod fees;

pub mod demo;
pub mod legacy;
pub mod maintenance;
pub mod reports;

pub mod activity_transfer;

pub mod evidence_review;
pub mod exchange;

pub mod evidence_recovery;

pub const SCHEMA_VERSION: i64 = 12;
pub const DEFAULT_WORKSPACE_ID: &str = "00000000-0000-4000-8000-000000000001";
const APPLICATION_ID: i64 = 0x4354_544c;

#[derive(Debug)]
pub enum StorageError {
    Io(std::io::Error),
    Sql(rusqlite::Error),
    InvalidDatabase,
    InvalidName,
    UnsupportedSchema(i64),
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "Storage I/O error: {error}"),
            Self::Sql(error) => write!(f, "SQLite error: {error}"),
            Self::InvalidDatabase => write!(f, "Not a recognized CertTally workspace database"),
            Self::InvalidName => write!(
                f,
                "Name must contain 1 to 120 characters without control characters"
            ),
            Self::UnsupportedSchema(version) => write!(f, "Unsupported schema version: {version}"),
        }
    }
}

impl Error for StorageError {}

impl From<std::io::Error> for StorageError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<rusqlite::Error> for StorageError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sql(error)
    }
}

pub struct Workspace {
    directory: PathBuf,
    connection: Connection,
}

impl Workspace {
    pub fn open_default(root: &Path) -> Result<Self, StorageError> {
        let parent = root.join("workspaces");
        create_private_dir(&parent)?;
        workspaces::directory_is_real(&parent)?;
        let directory = parent.join(DEFAULT_WORKSPACE_ID);
        match fs::symlink_metadata(&directory) {
            Ok(_) => Self::open_existing(root, DEFAULT_WORKSPACE_ID),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if let Err(error) =
                    workspaces::create_workspace(root, DEFAULT_WORKSPACE_ID, "Personal")
                {
                    if !directory.try_exists()? {
                        return Err(error);
                    }
                }
                Self::open_existing(root, DEFAULT_WORKSPACE_ID)
            }
            Err(error) => Err(error.into()),
        }
    }

    pub fn database_path(&self) -> PathBuf {
        self.directory.join("certtally.db")
    }

    pub fn schema_version(&self) -> Result<i64, StorageError> {
        Ok(self
            .connection
            .pragma_query_value(None, "user_version", |row| row.get(0))?)
    }

    pub fn name(&self) -> Result<String, StorageError> {
        Ok(self.connection.query_row(
            "SELECT display_name FROM workspace_metadata WHERE id = 1",
            [],
            |row| row.get(0),
        )?)
    }
}

fn create_private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

fn configure(
    connection: &mut Connection,
    workspace_id: &str,
    display_name: &str,
) -> Result<(), StorageError> {
    configure_at_version(connection, workspace_id, display_name, SCHEMA_VERSION)
}

fn configure_at_version(
    connection: &mut Connection,
    workspace_id: &str,
    display_name: &str,
    target: i64,
) -> Result<(), StorageError> {
    if !(1..=SCHEMA_VERSION).contains(&target) {
        return Err(StorageError::UnsupportedSchema(target));
    }
    connection.busy_timeout(Duration::from_secs(5))?;
    let version: i64 = connection.pragma_query_value(None, "user_version", |r| r.get(0))?;
    connection.pragma_update(None, "foreign_keys", target < 12 || version >= 12)?;
    let migrated = migrate_at_version(connection, workspace_id, display_name, target);
    let legacy_reset = connection.pragma_update(None, "legacy_alter_table", false);
    let foreign_keys_restored = connection.pragma_update(None, "foreign_keys", true);
    migrated?;
    legacy_reset?;
    foreign_keys_restored?;
    connection.pragma_update(None, "journal_mode", "WAL")?;
    Ok(())
}

fn migrate_at_version(
    connection: &mut Connection,
    workspace_id: &str,
    display_name: &str,
    target: i64,
) -> Result<(), StorageError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let application_id: i64 =
        transaction.pragma_query_value(None, "application_id", |row| row.get(0))?;
    let version: i64 = transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;

    if application_id == 0 && version == 0 {
        let objects: i64 = transaction.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*'",
            [],
            |row| row.get(0),
        )?;
        if objects != 0 {
            return Err(StorageError::InvalidDatabase);
        }
        transaction.execute_batch(include_str!("schema_v1.sql"))?;
        transaction.execute(
            "INSERT INTO workspace_metadata (id, workspace_id, display_name) VALUES (1, ?1, ?2)",
            params![workspace_id, display_name],
        )?;
        transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
        transaction.pragma_update(None, "user_version", 1)?;
    } else {
        if application_id != APPLICATION_ID {
            return Err(StorageError::InvalidDatabase);
        }
        if !(1..=target).contains(&version) {
            return Err(StorageError::UnsupportedSchema(version));
        }
        let actual_id: String = transaction.query_row(
            "SELECT workspace_id FROM workspace_metadata WHERE id = 1",
            [],
            |row| row.get(0),
        )?;
        if actual_id != workspace_id {
            return Err(StorageError::InvalidDatabase);
        }
    }
    let version: i64 = transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version == 1 && target >= 2 {
        transaction.execute_batch(include_str!("schema_v2.sql"))?;
        transaction.pragma_update(None, "user_version", 2)?;
    }
    if version <= 2 && target >= 3 {
        transaction.execute_batch(include_str!("schema_v3.sql"))?;
        transaction.pragma_update(None, "user_version", 3)?;
    }
    if version <= 3 && target >= 4 {
        transaction.execute_batch(include_str!("schema_v4.sql"))?;
        transaction.pragma_update(None, "user_version", 4)?;
    }
    if version <= 4 && target >= 5 {
        transaction.execute_batch(include_str!("schema_v5.sql"))?;
        transaction.pragma_update(None, "user_version", 5)?;
    }
    if version <= 5 && target >= 6 {
        transaction.execute_batch(include_str!("schema_v6.sql"))?;
        transaction.pragma_update(None, "user_version", 6)?;
    }
    if version <= 6 && target >= 7 {
        transaction.execute_batch(include_str!("schema_v7.sql"))?;
        transaction.pragma_update(None, "user_version", 7)?;
    }
    if version <= 7 && target >= 8 {
        transaction.execute_batch(include_str!("schema_v8.sql"))?;
        transaction.pragma_update(None, "user_version", 8)?;
    }
    if version <= 8 && target >= 9 {
        transaction.execute_batch(include_str!("schema_v9.sql"))?;
        transaction.pragma_update(None, "user_version", 9)?;
    }
    if version <= 9 && target >= 10 {
        transaction.execute_batch(include_str!("schema_v10.sql"))?;
        transaction.pragma_update(None, "user_version", 10)?;
    }
    if version <= 10 && target >= 11 {
        transaction.execute_batch(include_str!("schema_v11.sql"))?;
        transaction.pragma_update(None, "user_version", 11)?;
    }
    if version < 12 && target >= 12 {
        transaction.execute_batch(include_str!("schema_v12.sql"))?;
        let bundled = certtally_core::templates::TemplatePack::from_json(include_bytes!(
            "../../../templates/certifications/provider-starter-pack.json"
        ))
        .map_err(|_| StorageError::InvalidDatabase)?;
        for template in bundled
            .templates
            .iter()
            .filter(|t| t.id.starts_with("isc2."))
        {
            let payload =
                serde_json::to_string(template).map_err(|_| StorageError::InvalidDatabase)?;
            transaction.execute("INSERT INTO cycle_credit_grace SELECT cycle_id,90 FROM cycle_template_snapshots WHERE template_id=?1 AND template_revision=?2 AND payload=?3", rusqlite::params![template.id,template.revision,payload])?;
        }
        for template in bundled.templates.iter().filter(|t| t.id == "eccouncil.ceh") {
            let payload =
                serde_json::to_string(template).map_err(|_| StorageError::InvalidDatabase)?;
            transaction.execute("INSERT INTO independent_credit_periods SELECT cycle_id FROM cycle_template_snapshots WHERE template_id=?1 AND template_revision=?2 AND payload=?3", rusqlite::params![template.id,template.revision,payload])?;
        }
        let mut check = transaction.prepare("PRAGMA foreign_key_check")?;
        if check.query([])?.next()?.is_some() {
            return Err(StorageError::InvalidDatabase);
        }
        transaction.pragma_update(None, "user_version", 12)?;
    }
    transaction.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initializes_and_reopens_default_workspace() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        assert_eq!(workspace.schema_version().unwrap(), SCHEMA_VERSION);
        assert_eq!(workspace.name().unwrap(), "Personal");
        assert!(workspace.database_path().is_file());
        assert!(workspace.directory.join("evidence").is_dir());
        workspace
            .connection
            .execute("INSERT INTO categories (name) VALUES ('Training')", [])
            .unwrap();
        drop(workspace);
        let reopened = Workspace::open_default(root.path()).unwrap();
        let count: i64 = reopened
            .connection
            .query_row("SELECT count(*) FROM categories", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn enables_foreign_keys_and_wal() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        let foreign_keys: i64 = workspace
            .connection
            .pragma_query_value(None, "foreign_keys", |row| row.get(0))
            .unwrap();
        let mode: String = workspace
            .connection
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(foreign_keys, 1);
        assert_eq!(mode, "wal");
    }

    #[test]
    fn refuses_unrelated_databases() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch("CREATE TABLE unrelated (id INTEGER PRIMARY KEY);")
            .unwrap();
        assert!(matches!(
            configure(&mut connection, DEFAULT_WORKSPACE_ID, "Personal"),
            Err(StorageError::InvalidDatabase)
        ));
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 0);
    }

    #[test]
    fn refuses_future_schema_without_downgrade() {
        let mut connection = Connection::open_in_memory().unwrap();
        configure(&mut connection, DEFAULT_WORKSPACE_ID, "Personal").unwrap();
        connection
            .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        assert!(matches!(
            configure(&mut connection, DEFAULT_WORKSPACE_ID, "Personal"),
            Err(StorageError::UnsupportedSchema(version)) if version == SCHEMA_VERSION + 1
        ));
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION + 1);
    }

    #[test]
    fn rejects_wrong_workspace_identity() {
        let mut connection = Connection::open_in_memory().unwrap();
        configure(&mut connection, DEFAULT_WORKSPACE_ID, "Personal").unwrap();
        assert!(matches!(
            configure(&mut connection, "other", "Other"),
            Err(StorageError::InvalidDatabase)
        ));
    }

    #[test]
    fn rejects_empty_and_duplicate_category_names() {
        let mut connection = Connection::open_in_memory().unwrap();
        configure(&mut connection, DEFAULT_WORKSPACE_ID, "Personal").unwrap();
        connection
            .execute("INSERT INTO categories (name) VALUES ('Training')", [])
            .unwrap();
        assert!(connection
            .execute("INSERT INTO categories (name) VALUES ('training')", [])
            .is_err());
        assert!(connection
            .execute("INSERT INTO categories (name) VALUES ('   ')", [])
            .is_err());
    }

    #[test]
    fn migrates_v1_without_losing_metadata_or_categories() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(include_str!("schema_v1.sql"))
            .unwrap();
        connection
            .execute(
                "INSERT INTO workspace_metadata VALUES (1, ?1, 'Existing')",
                [DEFAULT_WORKSPACE_ID],
            )
            .unwrap();
        connection
            .execute("INSERT INTO categories (name) VALUES ('Existing')", [])
            .unwrap();
        connection
            .pragma_update(None, "application_id", APPLICATION_ID)
            .unwrap();
        connection.pragma_update(None, "user_version", 1).unwrap();
        configure(&mut connection, DEFAULT_WORKSPACE_ID, "Personal").unwrap();
        configure(&mut connection, DEFAULT_WORKSPACE_ID, "Personal").unwrap();
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        let name: String = connection
            .query_row("SELECT display_name FROM workspace_metadata", [], |row| {
                row.get(0)
            })
            .unwrap();
        let category: String = connection
            .query_row("SELECT name FROM categories", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        assert_eq!(name, "Existing");
        assert_eq!(category, "Existing");
    }

    #[test]
    fn failed_migration_rolls_back_schema_and_version() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(include_str!("schema_v1.sql"))
            .unwrap();
        connection
            .execute(
                "INSERT INTO workspace_metadata VALUES (1, ?1, 'Existing')",
                [DEFAULT_WORKSPACE_ID],
            )
            .unwrap();
        connection
            .execute_batch("CREATE TABLE certifications (id TEXT PRIMARY KEY);")
            .unwrap();
        connection
            .pragma_update(None, "application_id", APPLICATION_ID)
            .unwrap();
        connection.pragma_update(None, "user_version", 1).unwrap();
        assert!(configure(&mut connection, DEFAULT_WORKSPACE_ID, "Personal").is_err());
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        let count: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name = 'renewal_programs'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(version, 1);
        assert_eq!(count, 0);
    }

    #[test]
    fn rejects_invalid_dates_and_negative_quantities() {
        let mut connection = Connection::open_in_memory().unwrap();
        configure(&mut connection, DEFAULT_WORKSPACE_ID, "Personal").unwrap();
        for sql in [
            "INSERT INTO activities (id,title,kind,completed_on) VALUES ('a','Course','course','2025-02-29')",
            "INSERT INTO activities (id,title,kind,completed_on) VALUES ('a','Course','course','not-a-date')",
            "INSERT INTO activities (id,title,kind,completed_on) VALUES ('a','Course','course','0000-01-01')",
            "INSERT INTO activities (id,title,kind,hours_milli) VALUES ('a','Course','course',-1)",
            "INSERT INTO activities (id,title,kind,started_on,completed_on) VALUES ('a','Course','course','2026-02-01','2026-01-01')",
            "INSERT INTO certifications (id,title,kind,expires_on) VALUES ('c','Cert','lifetime','2026-01-01')",
        ] {
            assert!(connection.execute(sql, []).is_err(), "Unexpectedly accepted: {sql}");
        }
        connection.execute("INSERT INTO activities (id,title,kind,completed_on,hours_milli) VALUES ('a','Course','course','2024-02-29',0)", []).unwrap();
        let amounts: (Option<i64>, Option<i64>) = connection
            .query_row(
                "SELECT hours_milli, official_credit_milli FROM activities",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(amounts, (Some(0), None));
    }

    #[test]
    fn cycles_keep_rule_revision_and_cannot_overlap() {
        let mut connection = Connection::open_in_memory().unwrap();
        configure(&mut connection, DEFAULT_WORKSPACE_ID, "Personal").unwrap();
        connection.execute_batch("INSERT INTO renewal_programs (id,name) VALUES ('p','Program');
            INSERT INTO program_versions (id,program_id,revision,credit_unit,cycle_minimum_milli) VALUES ('v1','p',1,'CPE',50000);
            INSERT INTO program_versions (id,program_id,revision,credit_unit,cycle_minimum_milli) VALUES ('v2','p',2,'CPE',60000);
            INSERT INTO certifications (id,title,kind) VALUES ('c','Cert','renewable'),('d','Other','renewable'),('l','Lifetime','lifetime');
            INSERT INTO renewal_cycles (id,certification_id,program_version_id,starts_on,ends_on) VALUES ('r1','c','v1','2023-01-01','2025-12-31');
            INSERT INTO renewal_cycles (id,certification_id,program_version_id,starts_on,ends_on) VALUES ('r2','c','v2','2026-01-01','2028-12-31');").unwrap();
        for sql in [
            "UPDATE program_versions SET cycle_minimum_milli=999 WHERE id='v1'",
            "DELETE FROM program_versions WHERE id='v1'",
            "UPDATE renewal_cycles SET program_version_id='v2' WHERE id='r1'",
            "UPDATE renewal_cycles SET starts_on='2025-12-31' WHERE id='r2'",
            "INSERT INTO renewal_cycles (id,certification_id,starts_on,ends_on) VALUES ('r3','c','2024-01-01','2024-12-31')",
            "INSERT INTO renewal_cycles (id,certification_id,starts_on,ends_on) VALUES ('r3','l','2024-01-01','2024-12-31')",
            "UPDATE certifications SET kind='lifetime' WHERE id='c'",
            "INSERT INTO credential_events (id,certification_id,renewal_cycle_id,kind,occurred_on) VALUES ('e','d','r1','renewed','2025-12-31')",
        ] {
            assert!(connection.execute(sql, []).is_err(), "Unexpectedly accepted: {sql}");
        }
        connection.execute("INSERT INTO credential_events (id,certification_id,renewal_cycle_id,kind,occurred_on) VALUES ('e','c','r1','renewed','2025-12-31')", []).unwrap();
        let original: i64 = connection
            .query_row(
                "SELECT cycle_minimum_milli FROM program_versions WHERE id='v1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(original, 50000);
    }

    #[test]
    fn validates_fee_fields_without_assuming_unknown_is_zero() {
        let mut connection = Connection::open_in_memory().unwrap();
        configure(&mut connection, DEFAULT_WORKSPACE_ID, "Personal").unwrap();
        connection
            .execute(
                "INSERT INTO renewal_programs (id,name) VALUES ('p','Program')",
                [],
            )
            .unwrap();
        for sql in [
            "INSERT INTO program_versions (id,program_id,revision,fee_minor) VALUES ('v','p',1,100)",
            "INSERT INTO program_versions (id,program_id,revision,fee_minor,fee_currency,fee_exponent) VALUES ('v','p',1,100,'usd',2)",
            "INSERT INTO program_versions (id,program_id,revision,cycle_minimum_milli) VALUES ('v','p',1,0)",
        ] {
            assert!(connection.execute(sql, []).is_err(), "Unexpectedly accepted: {sql}");
        }
        connection
            .execute(
                "INSERT INTO program_versions (id,program_id,revision) VALUES ('v','p',1)",
                [],
            )
            .unwrap();
        let fee: Option<i64> = connection
            .query_row("SELECT fee_minor FROM program_versions", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(fee, None);
    }
}
