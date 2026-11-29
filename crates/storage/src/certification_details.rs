use crate::{CertificationRecord, Workspace};
use certtally_core::domain::{civil_date, Certification, CertificationKind};
use certtally_core::templates::{CertificationKind as TemplateKind, Template, TemplateData};
use rusqlite::{params, OptionalExtension};

fn validate_record(record: &CertificationRecord) -> Result<(), String> {
    let kind = match record.kind.as_str() {
        "renewable" => CertificationKind::Renewable,
        "fixed_expiry" => CertificationKind::FixedExpiry,
        "lifetime" => CertificationKind::Lifetime,
        "unknown" => CertificationKind::Unknown,
        _ => return Err("Invalid certification type.".into()),
    };
    Certification {
        title: record.title.clone(),
        provider: record.provider.clone(),
        kind,
        issued_on: record
            .issued_on
            .as_deref()
            .map(civil_date)
            .transpose()
            .map_err(|e| e.to_string())?,
        expires_on: record
            .expires_on
            .as_deref()
            .map(civil_date)
            .transpose()
            .map_err(|e| e.to_string())?,
    }
    .validate()
    .map_err(|e| e.to_string())?;
    for (field, max) in [
        (Some(record.title.as_str()), 120),
        (record.provider.as_deref(), 120),
        (record.credential_id.as_deref(), 512),
        (record.certificate_number.as_deref(), 512),
        (record.url.as_deref(), 2048),
    ] {
        if field.is_some_and(|s| {
            s.trim().is_empty() || s.chars().count() > max || s.chars().any(char::is_control)
        }) {
            return Err("Invalid certification text field.".into());
        }
    }
    if record.notes.as_deref().is_some_and(|s| {
        s.chars().count() > 20_000
            || s.chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    }) {
        return Err("Invalid certification notes.".into());
    }
    Ok(())
}

fn validate_template_kind(record: &CertificationRecord, template: &Template) -> Result<(), String> {
    template.validate().map_err(|e| e.to_string())?;
    let expected = match &template.data {
        TemplateData::Certification { kind, .. } => match kind {
            TemplateKind::Renewable => "renewable",
            TemplateKind::FixedExpiry => "fixed_expiry",
            TemplateKind::Lifetime => "lifetime",
            TemplateKind::Unknown => "unknown",
        },
        TemplateData::Activity { .. } => return Err("Choose a certification template.".into()),
    };
    if record.kind != expected {
        return Err("Certification type must match its selected template.".into());
    }
    Ok(())
}

impl Workspace {
    pub fn create_certification_with_template(
        &self,
        record: CertificationRecord,
        template: Option<&Template>,
    ) -> Result<CertificationRecord, String> {
        self.create_certification_with_files(record, template, &[], &[])
    }

    pub fn create_certification_with_files(
        &self,
        record: CertificationRecord,
        template: Option<&Template>,
        files: &[std::path::PathBuf],
        types: &[String],
    ) -> Result<CertificationRecord, String> {
        validate_record(&record)?;
        if let Some(template) = template {
            validate_template_kind(&record, template)?;
        }
        self.create_with_files("certification",files,types,|| {
        let record = self
            .create_certification(record)
            .map_err(|e| e.to_string())?;
        if let Some(template) = template {
            let payload = serde_json::to_string(template).map_err(|e| e.to_string())?;
            self.connection.execute("INSERT INTO certification_template_snapshots (certification_id, template_id, template_revision, payload) VALUES (?1, ?2, ?3, ?4)", params![record.id, template.id, template.revision, payload]).map_err(|e| e.to_string())?;
        }
        Ok((record.id.clone(),record))
        })
    }

    pub fn certification_template_snapshot(&self, id: &str) -> Result<Option<Template>, String> {
        let saved: Option<(String, u32, String)> = self.connection.query_row(
            "SELECT template_id, template_revision, payload FROM certification_template_snapshots WHERE certification_id=?1", [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        ).optional().map_err(|e| e.to_string())?;
        let Some((template_id, revision, payload)) = saved else {
            return Ok(None);
        };
        let template: Template = serde_json::from_str(&payload).map_err(|e| e.to_string())?;
        template.validate().map_err(|e| e.to_string())?;
        if template.id != template_id || template.revision != revision {
            return Err("Invalid certification template snapshot.".into());
        }
        Ok(Some(template))
    }

    pub fn update_certification_checked(&self, record: &CertificationRecord) -> Result<(), String> {
        validate_record(record)?;
        if let Some(template) = self.certification_template_snapshot(&record.id)? {
            validate_template_kind(record, &template)?;
        }
        if !self
            .update_certification(record)
            .map_err(|e| e.to_string())?
        {
            return Err("Certification no longer exists.".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use certtally_core::templates::TemplatePack;
    use rusqlite::Connection;

    fn input() -> CertificationRecord {
        CertificationRecord {
            title: "Example credential".into(),
            kind: "renewable".into(),
            issued_on: Some("2025-01-01".into()),
            ..Default::default()
        }
    }

    fn template() -> Template {
        TemplatePack::from_json(include_bytes!(
            "../../../templates/examples/example-pack.json"
        ))
        .unwrap()
        .templates
        .into_iter()
        .find(|item| {
            matches!(
                &item.data,
                TemplateData::Certification {
                    kind: TemplateKind::Renewable,
                    ..
                }
            )
        })
        .unwrap()
    }

    #[test]
    fn snapshot_survives_reopen_and_is_independent_of_catalogue() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        let template = template();
        let mut record = workspace
            .create_certification_with_template(input(), Some(&template))
            .unwrap();
        record.title = "Edited credential".into();
        workspace.update_certification_checked(&record).unwrap();
        drop(workspace);
        let workspace = Workspace::open_default(root.path()).unwrap();
        assert_eq!(
            workspace.certification(&record.id).unwrap(),
            Some(record.clone())
        );
        assert_eq!(
            workspace
                .certification_template_snapshot(&record.id)
                .unwrap(),
            Some(template)
        );
        assert!(workspace.delete_certification(&record.id).unwrap());
        assert_eq!(
            workspace
                .certification_template_snapshot(&record.id)
                .unwrap(),
            None
        );
    }

    #[test]
    fn rejects_inconsistent_template_and_invalid_dates_without_inserting() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        let mut record = input();
        record.kind = "lifetime".into();
        assert!(workspace
            .create_certification_with_template(record, Some(&template()))
            .is_err());
        let mut record = input();
        record.expires_on = Some("2024-02-30".into());
        assert!(workspace
            .create_certification_with_template(record, None)
            .is_err());
        assert!(workspace.certifications().unwrap().is_empty());
    }

    #[test]
    fn rolls_back_record_if_snapshot_insert_fails() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        workspace.connection.execute_batch("CREATE TRIGGER test_reject_snapshot BEFORE INSERT ON certification_template_snapshots BEGIN SELECT RAISE(ABORT, 'test'); END;").unwrap();
        assert!(workspace
            .create_certification_with_template(input(), Some(&template()))
            .is_err());
        assert!(workspace.certifications().unwrap().is_empty());
    }

    #[test]
    fn manual_records_and_snapshots_are_workspace_scoped() {
        let root = tempfile::tempdir().unwrap();
        let personal = Workspace::open_default(root.path()).unwrap();
        let other = Workspace::create(root.path(), "Other").unwrap();
        let other = Workspace::open_existing(root.path(), &other.id).unwrap();
        let manual = personal
            .create_certification_with_template(input(), None)
            .unwrap();
        assert_eq!(
            personal
                .certification_template_snapshot(&manual.id)
                .unwrap(),
            None
        );
        let linked = personal
            .create_certification_with_template(input(), Some(&template()))
            .unwrap();
        assert!(other.certification(&linked.id).unwrap().is_none());
        assert!(other
            .certification_template_snapshot(&linked.id)
            .unwrap()
            .is_none());
        let mut changed = linked;
        changed.kind = "unknown".into();
        assert!(personal.update_certification_checked(&changed).is_err());
    }

    #[test]
    fn migration_preserves_existing_certifications() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(include_str!("schema_v1.sql"))
            .unwrap();
        connection
            .execute_batch(include_str!("schema_v2.sql"))
            .unwrap();
        connection
            .execute(
                "INSERT INTO workspace_metadata VALUES (1, ?1, 'Existing')",
                [crate::DEFAULT_WORKSPACE_ID],
            )
            .unwrap();
        connection.execute("INSERT INTO certifications(id,title,kind) VALUES ('existing','Existing','lifetime')", []).unwrap();
        connection
            .pragma_update(None, "application_id", crate::APPLICATION_ID)
            .unwrap();
        connection.pragma_update(None, "user_version", 2).unwrap();
        crate::configure(&mut connection, crate::DEFAULT_WORKSPACE_ID, "Personal").unwrap();
        let title: String = connection
            .query_row(
                "SELECT title FROM certifications WHERE id='existing'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(title, "Existing");
        assert_eq!(version, crate::SCHEMA_VERSION);
    }
}
