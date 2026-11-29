use certtally_storage::{
    exchange::save_export,
    legacy::migration::{self, MigrationResult},
    Workspace,
};
use std::path::Path;
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

async fn run<T, F>(app: tauri::AppHandle, operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&Path) -> Result<T, String> + Send + 'static,
{
    let root = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = crate::m4_commands::OPERATIONS
            .lock()
            .map_err(|_| "Maintenance operation unavailable.")?;
        operation(&root)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn legacy_import_extended(
    app: tauri::AppHandle,
    include_evidence: bool,
) -> Result<Option<MigrationResult>, String> {
    run(app.clone(), move |root| {
        let Some(path) = app
            .dialog()
            .file()
            .add_filter("CPE Tracker SQLite", &["db", "sqlite", "sqlite3"])
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        let path = path.into_path().map_err(|e| e.to_string())?;
        let directory = if include_evidence {
            let Some(folder) = app.dialog().file().blocking_pick_folder() else {
                return Ok(None);
            };
            Some(folder.into_path().map_err(|e| e.to_string())?)
        } else {
            None
        };
        migration::import_with_evidence(root, &path, directory.as_deref()).map(Some)
    })
    .await
}

#[tauri::command]
pub async fn legacy_allocation_export(app: tauri::AppHandle) -> Result<bool, String> {
    run(app.clone(), move |root| {
        let Some(path) = app
            .dialog()
            .file()
            .add_filter("CPE Tracker SQLite", &["db", "sqlite", "sqlite3"])
            .blocking_pick_file()
        else {
            return Ok(false);
        };
        let bytes =
            migration::allocation_review(root, &path.into_path().map_err(|e| e.to_string())?)?;
        let Some(destination) = app
            .dialog()
            .file()
            .add_filter("JSON", &["json"])
            .set_file_name("legacy-allocation-review.json")
            .blocking_save_file()
        else {
            return Ok(false);
        };
        save_export(&destination.into_path().map_err(|e| e.to_string())?, &bytes)?;
        Ok(true)
    })
    .await
}

#[tauri::command]
pub async fn workspace_json_export(
    app: tauri::AppHandle,
    workspace_id: String,
) -> Result<bool, String> {
    run(app.clone(), move |root| {
        let workspace = Workspace::open_existing(root, &workspace_id).map_err(|e| e.to_string())?;
        let bytes = workspace.export_workspace_json()?;
        let Some(destination) = app
            .dialog()
            .file()
            .add_filter("JSON", &["json"])
            .set_file_name("certtally-workspace-data.json")
            .blocking_save_file()
        else {
            return Ok(false);
        };
        save_export(&destination.into_path().map_err(|e| e.to_string())?, &bytes)?;
        Ok(true)
    })
    .await
}
