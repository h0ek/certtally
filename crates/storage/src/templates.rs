mod archive;
use crate::{create_private_dir, workspaces::directory_is_real, StorageError};
use certtally_core::templates::{Template, TemplateError, TemplatePack, SCHEMA_VERSION};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::fmt;
use std::fs;
use std::path::Path;
use std::time::Duration;

const APPLICATION_ID: i64 = 0x4354_5443;
const CATALOG_VERSION: i64 = 1;
const MAX_REVISIONS: i64 = 10_000;

#[derive(Debug)]
pub enum CatalogError {
    Storage(StorageError),
    Validation(TemplateError),
    Conflict(String, u32),
    Missing(String, u32),
    Capacity,
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(error) => write!(f, "{error}"),
            Self::Validation(error) => write!(f, "{error}"),
            Self::Conflict(id, revision) => {
                write!(f, "Conflicting template {id} revision {revision}")
            }
            Self::Missing(id, revision) => write!(f, "Missing template {id} revision {revision}"),
            Self::Capacity => f.write_str("Template catalogue capacity reached"),
        }
    }
}

impl std::error::Error for CatalogError {}

impl From<StorageError> for CatalogError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error)
    }
}

impl From<rusqlite::Error> for CatalogError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error.into())
    }
}

impl From<std::io::Error> for CatalogError {
    fn from(error: std::io::Error) -> Self {
        Self::Storage(error.into())
    }
}

impl From<TemplateError> for CatalogError {
    fn from(error: TemplateError) -> Self {
        Self::Validation(error)
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImportResult {
    pub added: usize,
    pub unchanged: usize,
}

pub struct TemplateCatalog {
    connection: Connection,
}

fn encode(template: &Template) -> Result<String, TemplateError> {
    serde_json::to_string(template).map_err(|error| TemplateError(error.to_string()))
}

fn decode(json: &str) -> Result<Template, TemplateError> {
    let template: Template =
        serde_json::from_str(json).map_err(|error| TemplateError(error.to_string()))?;
    template.validate()?;
    Ok(template)
}

impl TemplateCatalog {
    pub fn open(root: &Path) -> Result<Self, CatalogError> {
        let directory = root.join("templates");
        create_private_dir(&directory)?;
        directory_is_real(&directory)?;
        let path = directory.join("catalog.db");
        match fs::symlink_metadata(&path) {
            Ok(metadata) if !metadata.file_type().is_file() => {
                return Err(StorageError::InvalidDatabase.into())
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let app_id: i64 = tx.pragma_query_value(None, "application_id", |row| row.get(0))?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if app_id == 0 && version == 0 {
            let objects: i64 = tx.query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*'",
                [],
                |row| row.get(0),
            )?;
            if objects != 0 {
                return Err(StorageError::InvalidDatabase.into());
            }
            tx.execute_batch("CREATE TABLE template_revisions (id TEXT NOT NULL, revision INTEGER NOT NULL CHECK(revision > 0), payload TEXT NOT NULL, PRIMARY KEY(id, revision)) STRICT;
                CREATE TRIGGER immutable_template_revision BEFORE UPDATE ON template_revisions BEGIN SELECT RAISE(ABORT, 'Create a new template revision instead'); END;")?;
            tx.pragma_update(None, "application_id", APPLICATION_ID)?;
            tx.pragma_update(None, "user_version", CATALOG_VERSION)?;
        } else if app_id != APPLICATION_ID {
            return Err(StorageError::InvalidDatabase.into());
        } else if version != CATALOG_VERSION {
            return Err(StorageError::UnsupportedSchema(version).into());
        }
        tx.commit()?;
        Ok(Self { connection })
    }

    pub fn import_json(&mut self, bytes: &[u8]) -> Result<ImportResult, CatalogError> {
        let pack = TemplatePack::from_json(bytes)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: i64 = tx.query_row("SELECT count(*) FROM template_revisions", [], |row| {
            row.get(0)
        })?;
        let mut count = existing;
        let mut result = ImportResult::default();
        for template in pack.templates {
            let current: Option<String> = tx
                .query_row(
                    "SELECT payload FROM template_revisions WHERE id=?1 AND revision=?2",
                    params![template.id, template.revision],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(current) = current {
                if decode(&current)? != template {
                    return Err(CatalogError::Conflict(template.id, template.revision));
                }
                result.unchanged += 1;
            } else {
                if count >= MAX_REVISIONS {
                    return Err(CatalogError::Capacity);
                }
                let payload = encode(&template)?;
                tx.execute(
                    "INSERT INTO template_revisions(id,revision,payload) VALUES (?1,?2,?3)",
                    params![template.id, template.revision, payload],
                )?;
                count += 1;
                result.added += 1;
            }
        }
        tx.commit()?;
        Ok(result)
    }

    pub fn get(&self, id: &str, revision: u32) -> Result<Template, CatalogError> {
        let payload: Option<String> = self
            .connection
            .query_row(
                "SELECT payload FROM template_revisions WHERE id=?1 AND revision=?2",
                params![id, revision],
                |row| row.get(0),
            )
            .optional()?;
        let template = decode(&payload.ok_or_else(|| CatalogError::Missing(id.into(), revision))?)?;
        if template.id != id || template.revision != revision {
            return Err(StorageError::InvalidDatabase.into());
        }
        Ok(template)
    }

    pub fn list_effective(&self, as_of: &str) -> Result<Vec<(String, u32)>, CatalogError> {
        certtally_core::domain::civil_date(as_of).map_err(|e| TemplateError(e.to_string()))?;
        let mut statement = self.connection.prepare("SELECT id,max(revision) FROM template_revisions WHERE json_extract(payload,'$.effective_on') IS NULL OR json_extract(payload,'$.effective_on')<=?1 GROUP BY id ORDER BY id")?;
        let rows = statement.query_map([as_of], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn today(&self) -> Result<String, CatalogError> {
        Ok(self
            .connection
            .query_row("SELECT date('now','localtime')", [], |row| row.get(0))?)
    }

    pub fn list_latest(&self) -> Result<Vec<(String, u32)>, CatalogError> {
        let mut statement = self
            .connection
            .prepare("SELECT id,max(revision) FROM template_revisions GROUP BY id ORDER BY id")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn export_json(&self, selection: &[(String, u32)]) -> Result<Vec<u8>, CatalogError> {
        if selection.is_empty() || selection.len() > certtally_core::templates::MAX_TEMPLATES {
            return Err(TemplateError("Invalid template selection count".into()).into());
        }
        let templates = selection
            .iter()
            .map(|(id, revision)| self.get(id, *revision))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(TemplatePack {
            schema_version: SCHEMA_VERSION,
            templates,
        }
        .to_json()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &[u8] = include_bytes!("../../../templates/examples/example-pack.json");

    #[test]
    fn future_policy_is_selected_only_from_its_effective_day() {
        let root = tempfile::tempdir().unwrap();
        let mut catalog = TemplateCatalog::open(root.path()).unwrap();
        catalog
            .import_json(include_bytes!(
                "../../../templates/certifications/provider-starter-pack.json"
            ))
            .unwrap();
        for (day, revision) in [("2026-12-31", 2), ("2027-01-01", 3)] {
            let effective = catalog.list_effective(day).unwrap();
            let selected = effective
                .iter()
                .find(|(id, _)| id.contains("cisa"))
                .unwrap();
            assert_eq!(selected.1, revision);
        }
        assert!(catalog.list_effective("2027-02-30").is_err());
    }

    #[test]
    fn persists_revisions_and_exports_selection() {
        let root = tempfile::tempdir().unwrap();
        let mut catalog = TemplateCatalog::open(root.path()).unwrap();
        assert_eq!(
            catalog.import_json(EXAMPLE).unwrap(),
            ImportResult {
                added: 2,
                unchanged: 0
            }
        );
        assert_eq!(
            catalog.import_json(EXAMPLE).unwrap(),
            ImportResult {
                added: 0,
                unchanged: 2
            }
        );
        let mut pack = TemplatePack::from_json(EXAMPLE).unwrap();
        pack.templates[0].revision = 2;
        pack.templates[0].title = "Updated example".into();
        catalog.import_json(&pack.to_json().unwrap()).unwrap();
        drop(catalog);
        let catalog = TemplateCatalog::open(root.path()).unwrap();
        let id = &pack.templates[0].id;
        assert_eq!(catalog.get(id, 2).unwrap(), pack.templates[0]);
        assert_ne!(catalog.get(id, 1).unwrap(), pack.templates[0]);
        assert!(catalog.list_latest().unwrap().contains(&(id.clone(), 2)));
        let json = catalog.export_json(&[(id.clone(), 1)]).unwrap();
        assert_eq!(TemplatePack::from_json(&json).unwrap().templates.len(), 1);
    }

    #[test]
    fn conflict_rolls_back_entire_pack() {
        let root = tempfile::tempdir().unwrap();
        let mut catalog = TemplateCatalog::open(root.path()).unwrap();
        catalog.import_json(EXAMPLE).unwrap();
        let mut pack = TemplatePack::from_json(EXAMPLE).unwrap();
        pack.templates[0].id = "custom.new-template".into();
        pack.templates[1].title = "Conflicting title".into();
        assert!(matches!(
            catalog.import_json(&pack.to_json().unwrap()),
            Err(CatalogError::Conflict(_, 1))
        ));
        assert!(matches!(
            catalog.get("custom.new-template", 1),
            Err(CatalogError::Missing(_, 1))
        ));
        assert_eq!(catalog.list_latest().unwrap().len(), 2);
    }

    #[test]
    fn rejects_unrelated_catalogue_database() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("templates");
        fs::create_dir(&directory).unwrap();
        let connection = Connection::open(directory.join("catalog.db")).unwrap();
        connection
            .execute("CREATE TABLE unrelated (id INTEGER)", [])
            .unwrap();
        assert!(TemplateCatalog::open(root.path()).is_err());
        let count: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name='unrelated'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn rejects_future_catalogue_schema() {
        let root = tempfile::tempdir().unwrap();
        let catalog = TemplateCatalog::open(root.path()).unwrap();
        catalog
            .connection
            .pragma_update(None, "user_version", CATALOG_VERSION + 1)
            .unwrap();
        drop(catalog);
        assert!(matches!(
            TemplateCatalog::open(root.path()),
            Err(CatalogError::Storage(StorageError::UnsupportedSchema(_)))
        ));
    }
}
