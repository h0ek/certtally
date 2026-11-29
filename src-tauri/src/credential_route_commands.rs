use certtally_storage::credential_routes::{AwardActivity, RouteChange, RouteReport};
use certtally_storage::Workspace;
use tauri::Manager;

async fn with_workspace<T, F>(
    app: tauri::AppHandle,
    workspace_id: String,
    operation: F,
) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(Workspace) -> Result<T, String> + Send + 'static,
{
    let root = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = crate::m4_commands::OPERATIONS
            .lock()
            .map_err(|_| "Storage operation unavailable.")?;
        let workspace =
            Workspace::open_existing(&root, &workspace_id).map_err(|e| e.to_string())?;
        operation(workspace)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn credential_award_get(
    app: tauri::AppHandle,
    workspace_id: String,
    certification_id: String,
) -> Result<Option<AwardActivity>, String> {
    with_workspace(app, workspace_id, move |workspace| {
        workspace.award_activity(&certification_id)
    })
    .await
}

#[tauri::command]
pub async fn credential_award_change(
    app: tauri::AppHandle,
    workspace_id: String,
    certification_id: String,
    as_of: String,
    remove: bool,
) -> Result<Option<AwardActivity>, String> {
    with_workspace(app, workspace_id, move |workspace| {
        workspace.change_award_activity(&certification_id, &as_of, remove)
    })
    .await
}

#[tauri::command]
pub async fn cycle_routes_list(
    app: tauri::AppHandle,
    workspace_id: String,
    certification_id: String,
    cycle_id: String,
    as_of: String,
) -> Result<RouteReport, String> {
    with_workspace(app, workspace_id, move |workspace| {
        workspace.route_report(&certification_id, &cycle_id, &as_of)
    })
    .await
}

#[tauri::command]
pub async fn cycle_routes_change(
    app: tauri::AppHandle,
    workspace_id: String,
    certification_id: String,
    cycle_id: String,
    as_of: String,
    change: RouteChange,
) -> Result<RouteReport, String> {
    with_workspace(app, workspace_id, move |workspace| {
        workspace.change_route(&certification_id, &cycle_id, &as_of, change)
    })
    .await
}
