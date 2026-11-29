use certtally_core::templates::{Template, TemplateData};
use certtally_storage::templates::TemplateCatalog;
use certtally_storage::{ActivityRecord, CategoryRecord, Workspace};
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

#[tauri::command]
pub async fn activity_templates(app: tauri::AppHandle) -> Result<Vec<Template>, String> {
    with_root(app, |root| {
        let catalog = TemplateCatalog::open(root).map_err(|e| e.to_string())?;
        let mut result = Vec::new();
        for (id, revision) in catalog.list_latest().map_err(|e| e.to_string())? {
            let template = catalog.get(&id, revision).map_err(|e| e.to_string())?;
            if matches!(&template.data, TemplateData::Activity { .. }) {
                result.push(template);
            }
        }
        result.sort_by_cached_key(|item| item.title.to_lowercase());
        Ok(result)
    })
    .await
}

#[tauri::command]
pub async fn activity_list(
    app: tauri::AppHandle,
    workspace_id: String,
) -> Result<Vec<ActivityRecord>, String> {
    with_root(app, move |root| {
        workspace(root, &workspace_id)?
            .activities()
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn activity_create(
    app: tauri::AppHandle,
    workspace_id: String,
    record: ActivityRecord,
    draft_token: Option<String>,
    draft_types: Option<Vec<String>>,
) -> Result<ActivityRecord, String> {
    with_root(app, move |root| {
        let w = workspace(root, &workspace_id)?;
        crate::draft_evidence::save(&workspace_id, "activity", draft_token, |files| {
            w.create_activity_with_typed_files(
                record,
                files,
                draft_types.as_deref().unwrap_or_default(),
            )
        })
    })
    .await
}

#[tauri::command]
pub async fn activity_update(
    app: tauri::AppHandle,
    workspace_id: String,
    record: ActivityRecord,
) -> Result<(), String> {
    with_root(app, move |root| {
        workspace(root, &workspace_id)?.update_activity_checked(&record)
    })
    .await
}

#[tauri::command]
pub async fn activity_delete(
    app: tauri::AppHandle,
    workspace_id: String,
    id: String,
) -> Result<(), String> {
    with_root(app, move |root| {
        if !workspace(root, &workspace_id)?
            .delete_activity(&id)
            .map_err(|e| e.to_string())?
        {
            return Err("Activity no longer exists.".into());
        }
        Ok(())
    })
    .await
}

fn category_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 120 || name.chars().any(char::is_control) {
        return Err(
            "Category name must contain 1–120 characters without control characters.".into(),
        );
    }
    Ok(name)
}

#[tauri::command]
pub async fn category_create(
    app: tauri::AppHandle,
    workspace_id: String,
    name: String,
) -> Result<CategoryRecord, String> {
    with_root(app, move |root| {
        workspace(root, &workspace_id)?
            .create_category(category_name(&name)?)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn category_rename(
    app: tauri::AppHandle,
    workspace_id: String,
    id: i64,
    name: String,
) -> Result<(), String> {
    with_root(app, move |root| {
        if !workspace(root, &workspace_id)?
            .rename_category(id, category_name(&name)?)
            .map_err(|e| e.to_string())?
        {
            return Err("Category no longer exists.".into());
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn category_delete(
    app: tauri::AppHandle,
    workspace_id: String,
    id: i64,
) -> Result<(), String> {
    with_root(app, move |root| {
        if !workspace(root, &workspace_id)?
            .delete_category(id)
            .map_err(|e| e.to_string())?
        {
            return Err("Category no longer exists.".into());
        }
        Ok(())
    })
    .await
}
