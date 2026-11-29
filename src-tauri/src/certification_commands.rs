use certtally_core::templates::{Template, TemplateData};
use certtally_storage::templates::TemplateCatalog;
use certtally_storage::{CategoryRecord, CertificationRecord, Workspace};
use serde::{Deserialize, Serialize};
use std::path::Path;
use tauri::Manager;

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

fn workspace(root: &Path, id: &str) -> Result<Workspace, String> {
    Workspace::open_existing(root, id).map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateSelection {
    id: String,
    revision: u32,
}

#[derive(Serialize)]
pub struct TemplateSummary {
    id: String,
    revision: u32,
    title: String,
    provider: Option<String>,
}

#[tauri::command]
pub async fn certification_templates(
    app: tauri::AppHandle,
) -> Result<Vec<TemplateSummary>, String> {
    with_root(app, |root| {
        let catalog = TemplateCatalog::open(root).map_err(|e| e.to_string())?;
        let mut result = Vec::new();
        for (id, revision) in catalog
            .list_effective(&catalog.today().map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?
        {
            let template = catalog.get(&id, revision).map_err(|e| e.to_string())?;
            if matches!(template.data, TemplateData::Certification { .. }) {
                result.push(TemplateSummary {
                    id,
                    revision,
                    title: template.title,
                    provider: template.provider,
                });
            }
        }
        result.sort_by_cached_key(|item| item.title.to_lowercase());
        Ok(result)
    })
    .await
}

#[tauri::command]
pub async fn certification_list(
    app: tauri::AppHandle,
    workspace_id: String,
) -> Result<Vec<CertificationRecord>, String> {
    with_root(app, move |root| {
        workspace(root, &workspace_id)?
            .certifications()
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn certification_categories(
    app: tauri::AppHandle,
    workspace_id: String,
) -> Result<Vec<CategoryRecord>, String> {
    with_root(app, move |root| {
        workspace(root, &workspace_id)?
            .categories()
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn certification_snapshot(
    app: tauri::AppHandle,
    workspace_id: String,
    id: String,
) -> Result<Option<Template>, String> {
    with_root(app, move |root| {
        workspace(root, &workspace_id)?.certification_template_snapshot(&id)
    })
    .await
}

#[tauri::command]
pub async fn certification_create(
    app: tauri::AppHandle,
    workspace_id: String,
    record: CertificationRecord,
    template: Option<TemplateSelection>,
    draft_token: Option<String>,
    draft_types: Option<Vec<String>>,
) -> Result<CertificationRecord, String> {
    with_root(app, move |root| {
        let selected = template
            .map(|selection| {
                let catalog = TemplateCatalog::open(root).map_err(|e| e.to_string())?;
                catalog
                    .get(&selection.id, selection.revision)
                    .map_err(|e| e.to_string())
            })
            .transpose()?;
        let w = workspace(root, &workspace_id)?;
        crate::draft_evidence::save(&workspace_id, "certification", draft_token, |files| {
            w.create_certification_with_files(
                record,
                selected.as_ref(),
                files,
                draft_types.as_deref().unwrap_or_default(),
            )
        })
    })
    .await
}

#[tauri::command]
pub async fn certification_update(
    app: tauri::AppHandle,
    workspace_id: String,
    record: CertificationRecord,
) -> Result<(), String> {
    with_root(app, move |root| {
        workspace(root, &workspace_id)?.update_certification_checked(&record)
    })
    .await
}

#[tauri::command]
pub async fn certification_delete(
    app: tauri::AppHandle,
    workspace_id: String,
    id: String,
) -> Result<(), String> {
    with_root(app, move |root| {
        if !workspace(root, &workspace_id)?
            .delete_certification(&id)
            .map_err(|e| e.to_string())?
        {
            return Err("Certification no longer exists.".into());
        }
        Ok(())
    })
    .await
}
