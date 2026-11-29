use super::{decode, encode, ImportResult, Template, TemplateCatalog, MAX_REVISIONS};
use crate::evidence::{read_regular, save_new};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::Path};

const MAX_ARCHIVE: u64 = 64 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogueArchive {
    format_version: u32,
    template_schema: u32,
    templates: Vec<Template>,
}

impl TemplateCatalog {
    pub fn backup_catalogue(&self, path: &Path) -> Result<(), String> {
        save_new(path, &self.catalogue_bytes()?)
    }

    pub(crate) fn catalogue_bytes(&self) -> Result<Vec<u8>, String> {
        let mut stmt = self
            .connection
            .prepare("SELECT id,revision,payload FROM template_revisions ORDER BY id,revision")
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        let mut templates = Vec::new();
        let mut size = 0_u64;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let id: String = row.get(0).map_err(|e| e.to_string())?;
            let revision: u32 = row.get(1).map_err(|e| e.to_string())?;
            let payload: String = row.get(2).map_err(|e| e.to_string())?;
            size = size
                .checked_add(payload.len() as u64)
                .ok_or("Catalogue size overflow")?;
            if size > MAX_ARCHIVE || templates.len() >= MAX_REVISIONS as usize {
                return Err("Catalogue exceeds backup limits.".into());
            }
            let template = decode(&payload).map_err(|e| e.to_string())?;
            if template.id != id || template.revision != revision {
                return Err("Invalid catalogue identity.".into());
            }
            templates.push(template);
        }
        let archive = CatalogueArchive {
            format_version: 1,
            template_schema: certtally_core::templates::SCHEMA_VERSION,
            templates,
        };
        let bytes = serde_json::to_vec(&archive).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_ARCHIVE {
            return Err("Catalogue exceeds backup limits.".into());
        }
        Ok(bytes)
    }

    pub fn restore_catalogue(&mut self, path: &Path) -> Result<ImportResult, String> {
        let bytes = if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
        {
            crate::backups::bundled_catalogue(path)?
        } else {
            read_regular(path, MAX_ARCHIVE)?
        };
        let archive: CatalogueArchive =
            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if archive.format_version != 1
            || archive.template_schema != certtally_core::templates::SCHEMA_VERSION
            || archive.templates.len() > MAX_REVISIONS as usize
        {
            return Err("Unsupported catalogue backup.".into());
        }
        let mut seen = HashSet::new();
        for template in &archive.templates {
            template.validate().map_err(|e| e.to_string())?;
            if !seen.insert((&template.id, template.revision)) {
                return Err("Duplicate template revision in backup.".into());
            }
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let count: i64 = tx
            .query_row("SELECT count(*) FROM template_revisions", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        let mut result = ImportResult::default();
        for template in &archive.templates {
            let old: Option<String> = tx
                .query_row(
                    "SELECT payload FROM template_revisions WHERE id=?1 AND revision=?2",
                    params![template.id, template.revision],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if let Some(old) = old {
                if decode(&old).map_err(|e| e.to_string())? != *template {
                    return Err(format!(
                        "Conflicting template {} revision {}. Nothing imported.",
                        template.id, template.revision
                    ));
                }
                result.unchanged += 1;
            } else {
                if count + result.added as i64 >= MAX_REVISIONS {
                    return Err("Catalogue capacity reached.".into());
                }
                tx.execute(
                    "INSERT INTO template_revisions(id,revision,payload) VALUES(?1,?2,?3)",
                    params![
                        template.id,
                        template.revision,
                        encode(template).map_err(|e| e.to_string())?
                    ],
                )
                .map_err(|e| e.to_string())?;
                result.added += 1;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(result)
    }
}

impl TemplateCatalog {
    pub fn list_revisions(&self, id: &str) -> Result<Vec<u32>, super::CatalogError> {
        if !certtally_core::templates::valid_template_id(id) {
            return Err(certtally_core::templates::TemplateError(
                "Invalid template identity".into(),
            )
            .into());
        }
        let mut statement = self.connection.prepare(
            "SELECT revision FROM template_revisions WHERE id=?1 ORDER BY revision DESC",
        )?;
        let rows = statement.query_map([id], |row| row.get::<_, u32>(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_only_existing_revisions_for_requested_template() {
        let root = tempfile::tempdir().unwrap();
        let mut catalogue = TemplateCatalog::open(root.path()).unwrap();
        let mut pack = certtally_core::templates::TemplatePack::from_json(include_bytes!(
            "../../../../templates/examples/example-pack.json"
        ))
        .unwrap();
        catalogue.import_json(&pack.to_json().unwrap()).unwrap();
        let id = pack.templates[0].id.clone();
        let other_id = pack.templates[1].id.clone();
        pack.templates.truncate(1);
        pack.templates[0].revision = 4;
        catalogue.import_json(&pack.to_json().unwrap()).unwrap();
        assert_eq!(catalogue.list_revisions(&id).unwrap(), vec![4, 1]);
        assert_eq!(catalogue.list_revisions(&other_id).unwrap(), vec![1]);
        assert!(catalogue
            .list_revisions("unknown.template")
            .unwrap()
            .is_empty());
        assert!(catalogue.list_revisions("invalid").is_err());
    }

    #[test]
    fn full_catalogue_includes_old_revisions_and_rejects_conflict_atomically() {
        let root = tempfile::tempdir().unwrap();
        let source_root = root.path().join("source");
        let dest_root = root.path().join("dest");
        let mut source = TemplateCatalog::open(&source_root).unwrap();
        let fixture = include_bytes!("../../../../templates/examples/example-pack.json");
        source.import_json(fixture).unwrap();
        let mut pack = certtally_core::templates::TemplatePack::from_json(fixture).unwrap();
        pack.templates[0].revision = 2;
        pack.templates[0].title = "Second revision".into();
        source.import_json(&pack.to_json().unwrap()).unwrap();
        let archive = root.path().join("archive.json");
        source.backup_catalogue(&archive).unwrap();
        assert!(source.backup_catalogue(&archive).is_err());
        let mut dest = TemplateCatalog::open(&dest_root).unwrap();
        assert_eq!(dest.restore_catalogue(&archive).unwrap().added, 3);
        assert_eq!(dest.restore_catalogue(&archive).unwrap().unchanged, 3);
        assert!(dest.get(&pack.templates[0].id, 1).is_ok());
        let conflict_root = root.path().join("conflict");
        let mut conflict = TemplateCatalog::open(&conflict_root).unwrap();
        pack.templates[0].title = "Conflicting revision".into();
        pack.templates.truncate(1);
        conflict.import_json(&pack.to_json().unwrap()).unwrap();
        assert!(conflict.restore_catalogue(&archive).is_err());
        assert!(conflict.get(&pack.templates[0].id, 1).is_err());
    }
}
