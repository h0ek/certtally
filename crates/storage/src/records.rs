use super::{StorageError, Workspace};
use rusqlite::{params, OptionalExtension};
use uuid::Uuid;

macro_rules! records {
    ($record:ident, $table:literal, $create:ident, $get:ident, $list:ident, $update:ident, $delete:ident, {$($field:ident: $ty:ty),+ $(,)?}) => {
        #[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $record {
            pub id: String,
            $(pub $field: $ty,)+
        }

        impl $record {
            fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
                Ok(Self { id: row.get("id")?, $($field: row.get(stringify!($field))?,)+ })
            }
        }

        impl Workspace {
            pub fn $create(&self, mut record: $record) -> Result<$record, StorageError> {
                record.id = Uuid::new_v4().to_string();
                self.connection.execute(
                    concat!("INSERT INTO ", $table, " (id", $(",", stringify!($field),)+ ") VALUES (:id", $(",:", stringify!($field),)+ ")"),
                    params![record.id, $(record.$field,)+],
                )?;
                Ok(record)
            }

            pub fn $get(&self, id: &str) -> Result<Option<$record>, StorageError> {
                Ok(self.connection.query_row(
                    concat!("SELECT id", $(",", stringify!($field),)+ " FROM ", $table, " WHERE id=?1"),
                    [id], $record::read,
                ).optional()?)
            }

            pub fn $list(&self) -> Result<Vec<$record>, StorageError> {
                let mut statement = self.connection.prepare(concat!("SELECT id", $(",", stringify!($field),)+ " FROM ", $table, " ORDER BY title COLLATE NOCASE, id"))?;
                let rows = statement.query_map([], $record::read)?;
                Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
            }

            pub fn $update(&self, record: &$record) -> Result<bool, StorageError> {
                Ok(self.connection.execute(
                    concat!("UPDATE ", $table, " SET id=:id", $(",", stringify!($field), "=:", stringify!($field),)+ " WHERE id=:id"),
                    params![record.id, $(record.$field,)+],
                )? == 1)
            }

            pub fn $delete(&self, id: &str) -> Result<bool, StorageError> {
                Ok(self.connection.execute(concat!("DELETE FROM ", $table, " WHERE id=?1"), [id])? == 1)
            }
        }
    };
}

records!(CertificationRecord, "certifications", create_certification, certification, certifications, update_certification, delete_certification, {
    title: String,
    provider: Option<String>,
    kind: String,
    issued_on: Option<String>,
    expires_on: Option<String>,
    credential_id: Option<String>,
    certificate_number: Option<String>,
    category_id: Option<i64>,
    url: Option<String>,
    notes: Option<String>,
    archived: bool,
});

records!(ActivityRecord, "activities", create_activity, activity, activities, update_activity, delete_activity, {
    title: String,
    provider: Option<String>,
    kind: String,
    status: String,
    started_on: Option<String>,
    completed_on: Option<String>,
    hours_milli: Option<i64>,
    official_credit_milli: Option<i64>,
    official_credit_unit: Option<String>,
    claimed_credit_milli: Option<i64>,
    claimed_credit_unit: Option<String>,
    category_id: Option<i64>,
    related_certification_id: Option<String>,
    instructor: Option<String>,
    location: Option<String>,
    delivery_mode: Option<String>,
    reference: Option<String>,
    url: Option<String>,
    notes: Option<String>,
    evidence_required: Option<bool>,
    archived: bool,
});

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CategoryRecord {
    pub id: i64,
    pub name: String,
}

pub(crate) fn register_text_fold(connection: &rusqlite::Connection) -> rusqlite::Result<()> {
    use rusqlite::functions::FunctionFlags;
    connection.create_scalar_function(
        "text_fold",
        1,
        FunctionFlags::SQLITE_UTF8
            | FunctionFlags::SQLITE_DETERMINISTIC
            | FunctionFlags::SQLITE_INNOCUOUS,
        |ctx| Ok(ctx.get::<Option<String>>(0)?.map(|s| s.to_lowercase())),
    )
}

pub(crate) fn category_id(
    connection: &rusqlite::Connection,
    name: &str,
) -> rusqlite::Result<Option<i64>> {
    connection.query_row("SELECT id FROM categories WHERE text_fold(name)=text_fold(?1) ORDER BY (name COLLATE BINARY=?1) DESC,id LIMIT 1",
        [name], |row| row.get(0)).optional()
}

fn category_name(name: &str) -> Result<&str, StorageError> {
    let name = name.trim();
    if !(1..=120).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(StorageError::InvalidName);
    }
    Ok(name)
}

impl Workspace {
    pub fn create_category(&self, name: &str) -> Result<CategoryRecord, StorageError> {
        let name = category_name(name)?;
        let id = self.connection.query_row(
            "INSERT INTO categories(name) VALUES (coalesce((SELECT name FROM categories WHERE text_fold(name)=text_fold(?1) LIMIT 1),?1)) RETURNING id",
            [name],
            |row| row.get(0),
        )?;
        Ok(CategoryRecord {
            id,
            name: name.to_owned(),
        })
    }

    pub fn categories(&self) -> Result<Vec<CategoryRecord>, StorageError> {
        let mut statement = self
            .connection
            .prepare("SELECT id, name FROM categories ORDER BY name COLLATE NOCASE, id")?;
        let rows = statement.query_map([], |row| {
            Ok(CategoryRecord {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn rename_category(&self, id: i64, name: &str) -> Result<bool, StorageError> {
        Ok(self.connection.execute(
            "UPDATE categories SET name=coalesce((SELECT other.name FROM categories other WHERE other.id<>?2 AND text_fold(other.name)=text_fold(?1) LIMIT 1),?1) WHERE id=?2",
            params![category_name(name)?, id],
        )? == 1)
    }

    pub fn delete_category(&self, id: i64) -> Result<bool, StorageError> {
        Ok(self
            .connection
            .execute("DELETE FROM categories WHERE id=?1", [id])?
            == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn certification() -> CertificationRecord {
        CertificationRecord {
            title: "Example certification".into(),
            kind: "renewable".into(),
            issued_on: Some("2025-01-01".into()),
            ..Default::default()
        }
    }

    fn activity() -> ActivityRecord {
        ActivityRecord {
            title: "Example course".into(),
            kind: "course".into(),
            status: "completed".into(),
            completed_on: Some("2025-02-01".into()),
            hours_milli: Some(1500),
            official_credit_milli: Some(0),
            ..Default::default()
        }
    }

    #[test]
    fn certification_roundtrip_update_archive_and_delete() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        let mut record = workspace.create_certification(certification()).unwrap();
        assert_eq!(
            workspace.certification(&record.id).unwrap(),
            Some(record.clone())
        );
        record.title = "Renamed".into();
        record.archived = true;
        record.notes = Some("Notes".into());
        assert!(workspace.update_certification(&record).unwrap());
        drop(workspace);
        let workspace = Workspace::open_default(root.path()).unwrap();
        assert_eq!(workspace.certifications().unwrap(), vec![record.clone()]);
        assert!(workspace.delete_certification(&record.id).unwrap());
        assert!(!workspace.delete_certification(&record.id).unwrap());
        assert!(workspace.certification(&record.id).unwrap().is_none());
        assert!(!workspace.update_certification(&record).unwrap());
    }

    #[test]
    fn activity_roundtrip_keeps_zero_distinct_from_unknown() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        let mut record = workspace.create_activity(activity()).unwrap();
        assert_eq!(
            workspace.activity(&record.id).unwrap(),
            Some(record.clone())
        );
        record.hours_milli = None;
        record.claimed_credit_milli = Some(0);
        record.evidence_required = Some(false);
        assert!(workspace.update_activity(&record).unwrap());
        assert_eq!(workspace.activities().unwrap(), vec![record.clone()]);
        assert!(workspace.delete_activity(&record.id).unwrap());
    }

    #[test]
    fn unicode_category_uniqueness_and_validation_preserve_existing_links() {
        let root = tempfile::tempdir().unwrap();
        let w = Workspace::open_default(root.path()).unwrap();
        let a = w.create_category(" ŁÓDŹ ").unwrap();
        let b = w.create_category("Inne").unwrap();
        assert!(w.create_category("łódź").is_err());
        assert!(w.rename_category(b.id, "łÓdź").is_err());
        for invalid in ["", "  ", "m\tn", &"x".repeat(121)] {
            assert!(w.create_category(invalid).is_err());
        }
        assert!(w.rename_category(a.id, "Łódź").unwrap());
        assert_eq!(category_id(&w.connection, "łódź").unwrap(), Some(a.id));
        w.connection.execute("INSERT INTO activities(id,title,status,kind,category_id) VALUES ('x','Test','planned','course',?1)",[a.id]).unwrap();
        assert!(w.delete_category(a.id).is_err());
        assert!(w.delete_category(b.id).unwrap());
    }

    #[test]
    fn rejects_invalid_records_and_preserves_existing_values() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        let mut record = workspace.create_activity(activity()).unwrap();
        let original = record.clone();
        record.hours_milli = Some(-1);
        assert!(workspace.update_activity(&record).is_err());
        assert_eq!(workspace.activity(&record.id).unwrap(), Some(original));
        let mut cert = certification();
        cert.expires_on = Some("2024-01-01".into());
        assert!(workspace.create_certification(cert).is_err());
    }

    #[test]
    fn prevents_deleting_referenced_records() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        let category = workspace.create_category(" Training ").unwrap();
        assert_eq!(category.name, "Training");
        assert!(workspace.create_category("training").is_err());
        let cert = workspace.create_certification(certification()).unwrap();
        let mut input = activity();
        input.category_id = Some(category.id);
        input.related_certification_id = Some(cert.id.clone());
        let act = workspace.create_activity(input).unwrap();
        assert!(workspace.delete_category(category.id).is_err());
        assert!(workspace.delete_certification(&cert.id).is_err());
        assert!(workspace.rename_category(category.id, "Courses").unwrap());
        assert_eq!(workspace.categories().unwrap()[0].name, "Courses");
        assert!(workspace.delete_activity(&act.id).unwrap());
        assert!(workspace.delete_category(category.id).unwrap());
        assert!(workspace.delete_certification(&cert.id).unwrap());
    }
}
