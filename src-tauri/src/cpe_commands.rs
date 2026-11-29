use certtally_storage::{cpe::CycleCreditPreview, Workspace};
use tauri::Manager;

#[tauri::command]
pub async fn cycle_credit_preview(
    app: tauri::AppHandle,
    workspace_id: String,
    certification_id: String,
    cycle_id: String,
    as_of: String,
) -> Result<CycleCreditPreview, String> {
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
            .cycle_credit_preview(&certification_id, &cycle_id, &as_of)
    })
    .await
    .map_err(|error| error.to_string())?
}
