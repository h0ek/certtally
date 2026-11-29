use certtally_storage::{evidence_recovery::OrphanReview, Workspace};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
pub async fn evidence_recover(
    app: tauri::AppHandle,
    workspace_id: String,
    id: String,
) -> Result<Option<bool>, String> {
    let root = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(source) = app.dialog().file().blocking_pick_file() else {
            return Ok(None);
        };
        let source = source.into_path().map_err(|error| error.to_string())?;
        let _guard = crate::m4_commands::OPERATIONS
            .lock()
            .map_err(|_| "Storage operation unavailable.")?;
        Workspace::open_existing(&root, &workspace_id)
            .map_err(|error| error.to_string())?
            .recover_evidence(&id, &source)
            .map(Some)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn evidence_orphan_review(
    app: tauri::AppHandle,
    workspace_id: String,
) -> Result<OrphanReview, String> {
    let root = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = crate::m4_commands::OPERATIONS
            .lock()
            .map_err(|_| "Storage operation unavailable.")?;
        Workspace::open_existing(&root, &workspace_id)
            .map_err(|error| error.to_string())?
            .review_orphan_evidence()
    })
    .await
    .map_err(|error| error.to_string())?
}
