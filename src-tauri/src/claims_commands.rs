use certtally_storage::Workspace;
use tauri::Manager;

#[tauri::command]
pub async fn cycle_claim_list(
    app: tauri::AppHandle,
    workspace_id: String,
    certification_id: String,
    cycle_id: String,
) -> Result<certtally_storage::claims::ClaimLedger, String> {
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
            .claim_ledger(&certification_id, &cycle_id)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn cycle_claim_change(
    app: tauri::AppHandle,
    workspace_id: String,
    certification_id: String,
    cycle_id: String,
    as_of: String,
    change: certtally_storage::claims::ClaimChange,
) -> Result<certtally_storage::claims::ClaimLedger, String> {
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
            .change_claim(&certification_id, &cycle_id, &as_of, change)
    })
    .await
    .map_err(|error| error.to_string())?
}
