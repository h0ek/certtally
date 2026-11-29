use crate::fees::Fee;
use crate::{create_private_dir, workspaces, Workspace, WorkspaceSummary};
use certtally_core::templates::{FeeCadence, TemplateData};
use std::path::Path;

impl Workspace {
    pub fn duplicate(&self, root: &Path) -> Result<WorkspaceSummary, String> {
        let scratch = tempfile::tempdir_in(&self.directory).map_err(|e| e.to_string())?;
        let archive = scratch.path().join("copy.zip");
        self.create_backup(&archive)?;
        Self::restore_backup(root, &archive)
    }

    pub fn fee_suggestions(&self, certification_id: Option<&str>) -> Result<Vec<Fee>, String> {
        let mut stmt = self.connection.prepare("SELECT c.id,c.title,r.id FROM certifications c JOIN renewal_cycles r ON r.certification_id=c.id WHERE c.archived=0 AND r.status='recorded' AND (?1 IS NULL OR c.id=?1) AND NOT EXISTS(SELECT 1 FROM fee_obligations f WHERE f.cycle_id=r.id) ORDER BY c.title,r.id").map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([certification_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut suggestions = Vec::new();
        for row in rows {
            let (cert, title, cycle) = row.map_err(|e| e.to_string())?;
            let Some(template) = self
                .renewal_cycles(&cert)?
                .into_iter()
                .find(|r| r.id == cycle)
                .and_then(|r| r.template)
            else {
                continue;
            };
            let TemplateData::Certification {
                requirements: Some(requirements),
                ..
            } = &template.data
            else {
                continue;
            };
            if requirements.fee_cadence != FeeCadence::PerCycle {
                continue;
            }
            let Some(fee) = &requirements.fee else {
                continue;
            };
            if let Some(policy) = &template.policy {
                let scope = serde_json::to_value(policy.fee_scope).map_err(|e| e.to_string())?;
                if scope.as_str() != Some("credential") || !policy.fee_options.is_empty() {
                    continue;
                }
            }
            suggestions.push(Fee { id: String::new(), title: format!("{} renewal fee", title.chars().take(105).collect::<String>()), due_on: None, amount_minor: Some(fee.minor_units), currency: fee.currency.clone(), exponent: fee.exponent, cycle_id: Some(cycle), notes: Some(format!("Suggested from {} revision {}. Verify amount, due date and issuer conditions before saving.", template.id, template.revision)), waived: false, certification_ids: vec![cert] });
        }
        Ok(suggestions)
    }
}

pub(crate) fn stage_workspace(
    root: &Path,
    name: &str,
    operation: impl FnOnce(&mut Workspace) -> Result<(), String>,
) -> Result<WorkspaceSummary, String> {
    stage_workspace_as(root, name, &uuid::Uuid::new_v4().to_string(), operation)
}

pub(crate) fn stage_workspace_as(
    root: &Path,
    name: &str,
    id: &str,
    operation: impl FnOnce(&mut Workspace) -> Result<(), String>,
) -> Result<WorkspaceSummary, String> {
    let parent = root.join("workspaces");
    create_private_dir(&parent).map_err(|e| e.to_string())?;
    workspaces::directory_is_real(&parent).map_err(|e| e.to_string())?;
    let staging = tempfile::Builder::new()
        .prefix(".import-")
        .tempdir_in(&parent)
        .map_err(|e| e.to_string())?;
    workspaces::create_workspace(staging.path(), id, name).map_err(|e| e.to_string())?;
    let created = WorkspaceSummary {
        id: id.into(),
        name: name.into(),
    };
    let mut workspace =
        Workspace::open_existing(staging.path(), &created.id).map_err(|e| e.to_string())?;
    operation(&mut workspace)?;
    workspace
        .connection
        .pragma_update(None, "journal_mode", "DELETE")
        .map_err(|e| e.to_string())?;
    workspace
        .connection
        .close()
        .map_err(|(_, e)| e.to_string())?;
    std::fs::rename(
        staging.path().join("workspaces").join(&created.id),
        parent.join(&created.id),
    )
    .map_err(|e| e.to_string())?;
    Ok(created)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copies_and_stages_without_touching_original() {
        let root = tempfile::tempdir().unwrap();
        let source = Workspace::open_default(root.path()).unwrap();
        source
            .connection
            .execute("INSERT INTO categories(name) VALUES('Example')", [])
            .unwrap();
        let copy = source.duplicate(root.path()).unwrap();
        assert_ne!(copy.id, crate::DEFAULT_WORKSPACE_ID);
        let copied = Workspace::open_existing(root.path(), &copy.id).unwrap();
        assert_eq!(copied.categories().unwrap(), source.categories().unwrap());
        copied.create_category("Copy only").unwrap();
        assert_eq!(source.categories().unwrap().len(), 1);
        assert!(stage_workspace(root.path(), "Failed", |_| Err("failure".into())).is_err());
        assert_eq!(Workspace::list(root.path()).unwrap().len(), 2);
    }
}
