use certtally_storage::{
    evidence_review::{AttachmentBatch, ReviewPage},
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
    let root = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = crate::m4_commands::OPERATIONS
            .lock()
            .map_err(|_| "Storage operation unavailable.")?;
        operation(&root)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn evidence_attach_batch(
    app: tauri::AppHandle,
    workspace_id: String,
    kind: String,
    id: String,
    evidence_type: Option<String>,
) -> Result<Option<AttachmentBatch>, String> {
    let picker = app.clone();
    let paths =
        tauri::async_runtime::spawn_blocking(move || picker.dialog().file().blocking_pick_files())
            .await
            .map_err(|error| error.to_string())?;
    let Some(paths) = paths else {
        return Ok(None);
    };
    if paths.len() > 25 {
        return Err("Select no more than 25 files at a time.".into());
    }
    let paths = paths
        .into_iter()
        .map(|path| path.into_path().map_err(|error| error.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    run(app, move |root| {
        Workspace::open_existing(root, &workspace_id)
            .map_err(|error| error.to_string())?
            .attach_evidence_batch_with_type(
                &kind,
                &id,
                &paths,
                evidence_type
                    .as_deref()
                    .unwrap_or(if kind == "fee" { "payment" } else { "other" }),
            )
            .map(Some)
    })
    .await
}

#[tauri::command]
pub async fn evidence_open_directory(
    app: tauri::AppHandle,
    workspace_id: String,
    id: String,
) -> Result<(), String> {
    run(app, move |root| {
        let path = Workspace::open_existing(root, &workspace_id)
            .map_err(|error| error.to_string())?
            .evidence_directory(&id)?;
        tauri_plugin_opener::open_path(path, None::<&str>).map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub async fn evidence_review_page(
    app: tauri::AppHandle,
    workspace_id: String,
    offset: u32,
) -> Result<ReviewPage, String> {
    run(app, move |root| {
        Workspace::open_existing(root, &workspace_id)
            .map_err(|error| error.to_string())?
            .review_evidence(offset)
    })
    .await
}
