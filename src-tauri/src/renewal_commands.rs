use certtally_core::templates::Template;
use certtally_storage::renewal::{CycleInput, CycleRecord};
use certtally_storage::templates::TemplateCatalog;
use certtally_storage::Workspace;
use serde::Deserialize;
use std::path::Path;
use tauri::Manager;

#[tauri::command]
pub async fn renewal_corrections(
    app: tauri::AppHandle,
    workspace_id: String,
    certification_id: String,
    cycle_id: String,
) -> Result<Vec<certtally_storage::renewal::correction::CorrectionRecord>, String> {
    with_root(app, move |root| {
        Workspace::open_existing(root, &workspace_id)
            .map_err(|e| e.to_string())?
            .cycle_corrections(&certification_id, &cycle_id)
    })
    .await
}

#[tauri::command]
pub async fn renewal_correct_dates(
    app: tauri::AppHandle,
    workspace_id: String,
    certification_id: String,
    cycle_id: String,
    request: certtally_storage::renewal::correction::CorrectionInput,
) -> Result<Option<String>, String> {
    with_root(app, move |root| {
        Workspace::open_existing(root, &workspace_id)
            .map_err(|e| e.to_string())?
            .correct_cycle_dates(&certification_id, &cycle_id, &request)
    })
    .await
}

#[tauri::command]
pub async fn renewal_void_cycle(
    app: tauri::AppHandle,
    workspace_id: String,
    certification_id: String,
    cycle_id: String,
    request: certtally_storage::renewal::correction::VoidInput,
) -> Result<certtally_storage::renewal::correction::VoidResult, String> {
    with_root(app, move |root| {
        Workspace::open_existing(root, &workspace_id)
            .map_err(|e| e.to_string())?
            .void_cycle(&certification_id, &cycle_id, &request)
    })
    .await
}

async fn with_root<T, F>(app: tauri::AppHandle, operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&Path) -> Result<T, String> + Send + 'static,
{
    let root = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = crate::m4_commands::OPERATIONS
            .lock()
            .map_err(|_| "Storage operation unavailable.")?;
        operation(&root)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum RuleSource {
    Unknown,
    Saved,
    Previous,
    Catalogue { id: String, revision: u32 },
    Manual { template: Box<Template> },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordCycle {
    input: CycleInput,
    current: bool,
    rules: RuleSource,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordRenewal {
    input: CycleInput,
    previous_id: String,
    event_kind: String,
    occurred_on: String,
    rules: RuleSource,
}

fn resolve(
    root: &Path,
    workspace: &Workspace,
    certification_id: &str,
    rules: RuleSource,
    previous: Option<&str>,
) -> Result<Option<Template>, String> {
    match rules {
        RuleSource::Unknown => Ok(None),
        RuleSource::Manual { template } => manual_rules(*template).map(Some),
        RuleSource::Saved => workspace
            .certification_template_snapshot(certification_id)?
            .map(Some)
            .ok_or_else(|| "No saved certification template.".into()),
        RuleSource::Previous => {
            let previous = previous.ok_or("No previous cycle selected.")?;
            workspace
                .renewal_cycles(certification_id)?
                .into_iter()
                .find(|cycle| cycle.id == previous)
                .and_then(|cycle| cycle.template)
                .map(Some)
                .ok_or_else(|| "No previous cycle template.".into())
        }
        RuleSource::Catalogue { id, revision } => {
            let catalog = TemplateCatalog::open(root).map_err(|e| e.to_string())?;
            catalog
                .get(&id, revision)
                .map(Some)
                .map_err(|e| e.to_string())
        }
    }
}

fn manual_rules(template: Template) -> Result<Template, String> {
    use certtally_core::templates::{CertificationKind, TemplateData};
    template.validate().map_err(|e| e.to_string())?;
    let valid_id = template.id.strip_prefix("manual.t-").is_some_and(|suffix| {
        suffix.len() == 32 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
    });
    if !valid_id
        || template.revision != 1
        || template.derived_from.is_some()
        || template
            .sources
            .iter()
            .any(|source| source.verified_on.is_some())
        || !matches!(
            &template.data,
            TemplateData::Certification {
                kind: CertificationKind::Renewable,
                requirements: Some(_)
            }
        )
    {
        return Err("Manual rules require a new, unverified renewable cycle snapshot.".into());
    }
    Ok(template)
}

#[tauri::command]
pub async fn renewal_list(
    app: tauri::AppHandle,
    workspace_id: String,
    certification_id: String,
) -> Result<Vec<CycleRecord>, String> {
    with_root(app, move |root| {
        Workspace::open_existing(root, &workspace_id)
            .map_err(|e| e.to_string())?
            .renewal_cycles(&certification_id)
    })
    .await
}

#[tauri::command]
pub async fn renewal_record_cycle(
    app: tauri::AppHandle,
    workspace_id: String,
    certification_id: String,
    request: RecordCycle,
) -> Result<(), String> {
    with_root(app, move |root| {
        let mut workspace =
            Workspace::open_existing(root, &workspace_id).map_err(|e| e.to_string())?;
        let template = resolve(root, &workspace, &certification_id, request.rules, None)?;
        workspace.record_cycle(
            &certification_id,
            &request.input,
            request.current,
            template.as_ref(),
        )
    })
    .await
}

#[tauri::command]
pub async fn renewal_record_event(
    app: tauri::AppHandle,
    workspace_id: String,
    certification_id: String,
    request: RecordRenewal,
) -> Result<Option<String>, String> {
    with_root(app, move |root| {
        let mut workspace =
            Workspace::open_existing(root, &workspace_id).map_err(|e| e.to_string())?;
        let template = resolve(
            root,
            &workspace,
            &certification_id,
            request.rules,
            Some(&request.previous_id),
        )?;
        workspace.record_renewal(
            &certification_id,
            &request.previous_id,
            &request.input,
            &request.event_kind,
            &request.occurred_on,
            template.as_ref(),
        )?;
        Ok(workspace
            .certification(&certification_id)
            .map_err(|e| e.to_string())?
            .and_then(|c| c.expires_on))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use certtally_core::templates::TemplatePack;

    #[test]
    fn manual_snapshot_requires_unverified_renewable_rules() {
        let pack =
            TemplatePack::from_json(include_bytes!("../../templates/examples/example-pack.json"))
                .unwrap();
        let mut template = pack.templates[0].clone();
        assert!(manual_rules(template.clone()).is_err());
        template.id = "manual.t-0123456789abcdef0123456789abcdef".into();
        assert_eq!(manual_rules(template.clone()).unwrap(), template);
        let mut invalid = template.clone();
        invalid.revision = 2;
        assert!(manual_rules(invalid).is_err());
        let mut invalid = template.clone();
        invalid.sources.push(certtally_core::templates::Source {
            url: "https://example.org/rules".into(),
            verified_on: Some("2026-01-01".into()),
        });
        assert!(manual_rules(invalid).is_err());
        let mut invalid = template;
        invalid.data = pack.templates[1].data.clone();
        assert!(manual_rules(invalid).is_err());
    }
}
