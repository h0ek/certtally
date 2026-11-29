use certtally_storage::{StorageError, Workspace, WorkspaceProfile, WorkspaceSummary};
use serde::Serialize;
use std::path::Path;
use tauri::Manager;

#[derive(Serialize)]
pub struct WorkspaceEntry {
    id: String,
    name: String,
}

impl From<WorkspaceSummary> for WorkspaceEntry {
    fn from(value: WorkspaceSummary) -> Self {
        Self {
            id: value.id,
            name: value.name,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageInfo {
    id: String,
    name: String,
    schema_version: i64,
    database_path: String,
}

async fn run_storage<T, F>(app: tauri::AppHandle, operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&Path) -> Result<T, StorageError> + Send + 'static,
{
    let root = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = crate::m4_commands::OPERATIONS
            .lock()
            .map_err(|_| "Storage operation unavailable.")?;
        operation(&root).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn list_workspaces(app: tauri::AppHandle) -> Result<Vec<WorkspaceEntry>, String> {
    run_storage(app, |root| {
        Ok(Workspace::list(root)?
            .into_iter()
            .map(WorkspaceEntry::from)
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn storage_info(app: tauri::AppHandle, id: String) -> Result<StorageInfo, String> {
    run_storage(app, move |root| {
        let workspace = Workspace::open_existing(root, &id)?;
        if workspace.is_archived()? {
            return Err(StorageError::InvalidDatabase);
        }
        Ok(StorageInfo {
            id,
            name: workspace.name()?,
            schema_version: workspace.schema_version()?,
            database_path: workspace.database_path().to_string_lossy().into_owned(),
        })
    })
    .await
}

#[tauri::command]
pub async fn create_workspace(
    app: tauri::AppHandle,
    name: String,
) -> Result<WorkspaceEntry, String> {
    run_storage(app, move |root| Ok(Workspace::create(root, &name)?.into())).await
}

#[tauri::command]
pub async fn rename_workspace(
    app: tauri::AppHandle,
    id: String,
    name: String,
) -> Result<WorkspaceEntry, String> {
    run_storage(app, move |root| {
        let workspace = Workspace::open_existing(root, &id)?;
        workspace.rename(&name)?;
        Ok(WorkspaceEntry {
            id,
            name: workspace.name()?,
        })
    })
    .await
}

#[tauri::command]
pub async fn workspace_profiles(app: tauri::AppHandle) -> Result<Vec<WorkspaceProfile>, String> {
    run_storage(app, Workspace::profiles).await
}

#[tauri::command]
pub async fn workspace_set_archived(
    app: tauri::AppHandle,
    id: String,
    archived: bool,
) -> Result<(), String> {
    run_storage(app, move |root| {
        Workspace::open_existing(root, &id)?.set_archived(archived)
    })
    .await
}
