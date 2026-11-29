use certtally_storage::{
    evidence::Evidence,
    fees::{Fee, FeeDetails, Payment},
    Workspace,
};
use serde::Serialize;
use std::{path::Path, sync::Mutex};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

pub(crate) static OPERATIONS: Mutex<()> = Mutex::new(());

async fn run<T, F>(app: tauri::AppHandle, operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&Path) -> Result<T, String> + Send + 'static,
{
    let root = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = OPERATIONS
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
pub async fn fee_list(
    app: tauri::AppHandle,
    workspace_id: String,
    certification_id: Option<String>,
) -> Result<Vec<FeeDetails>, String> {
    run(app, move |root| {
        workspace(root, &workspace_id)?.fees(certification_id.as_deref())
    })
    .await
}
#[tauri::command]
pub async fn fee_save(
    app: tauri::AppHandle,
    workspace_id: String,
    fee: Fee,
) -> Result<String, String> {
    run(app, move |root| {
        workspace(root, &workspace_id)?.save_fee(fee)
    })
    .await
}
#[tauri::command]
pub async fn fee_delete(
    app: tauri::AppHandle,
    workspace_id: String,
    id: String,
) -> Result<(), String> {
    run(app, move |root| {
        workspace(root, &workspace_id)?.delete_fee(&id)
    })
    .await
}
#[tauri::command]
pub async fn payment_save(
    app: tauri::AppHandle,
    workspace_id: String,
    payment: Payment,
) -> Result<String, String> {
    run(app, move |root| {
        workspace(root, &workspace_id)?.save_payment(payment)
    })
    .await
}
#[tauri::command]
pub async fn payment_delete(
    app: tauri::AppHandle,
    workspace_id: String,
    id: String,
) -> Result<(), String> {
    run(app, move |root| {
        workspace(root, &workspace_id)?.delete_payment(&id)
    })
    .await
}
#[tauri::command]
pub async fn evidence_list(
    app: tauri::AppHandle,
    workspace_id: String,
    kind: String,
    id: String,
) -> Result<Vec<Evidence>, String> {
    run(app, move |root| {
        workspace(root, &workspace_id)?.evidence_list(&kind, &id)
    })
    .await
}
#[tauri::command]
pub async fn evidence_attach(
    app: tauri::AppHandle,
    workspace_id: String,
    kind: String,
    id: String,
) -> Result<Option<Evidence>, String> {
    run(app.clone(), move |root| {
        let Some(path) = app.dialog().file().blocking_pick_file() else {
            return Ok(None);
        };
        let path = path.into_path().map_err(|e| e.to_string())?;
        workspace(root, &workspace_id)?
            .attach_evidence(&kind, &id, &path)
            .map(Some)
    })
    .await
}
#[tauri::command]
pub async fn evidence_update(
    app: tauri::AppHandle,
    workspace_id: String,
    id: String,
    label: String,
    evidence_type: String,
    notes: Option<String>,
    verification_url: Option<String>,
) -> Result<(), String> {
    run(app, move |root| {
        workspace(root, &workspace_id)?.update_evidence_details(
            &id,
            &label,
            &evidence_type,
            notes.as_deref(),
            verification_url.as_deref(),
        )
    })
    .await
}
#[tauri::command]
pub async fn evidence_verify(
    app: tauri::AppHandle,
    workspace_id: String,
    id: String,
) -> Result<(), String> {
    run(app, move |root| {
        workspace(root, &workspace_id)?
            .verified_evidence(&id)
            .map(|_| ())
    })
    .await
}
#[tauri::command]
pub async fn evidence_open(
    app: tauri::AppHandle,
    workspace_id: String,
    id: String,
) -> Result<(), String> {
    run(app, move |root| {
        let (evidence, path, _) = workspace(root, &workspace_id)?.verified_evidence(&id)?;
        if evidence.extension == "bin" {
            return Err("Unrecognized file type. Export it for manual inspection.".into());
        }
        tauri_plugin_opener::open_path(path, None::<&str>).map_err(|e| e.to_string())
    })
    .await
}
#[tauri::command]
pub async fn evidence_export(
    app: tauri::AppHandle,
    workspace_id: String,
    id: String,
) -> Result<bool, String> {
    run(app.clone(), move |root| {
        let (evidence, _, bytes) = workspace(root, &workspace_id)?.verified_evidence(&id)?;
        let safe_name = format!("evidence-{}.{}", evidence.id, evidence.extension);
        let Some(path) = app
            .dialog()
            .file()
            .set_file_name(&safe_name)
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = path.into_path().map_err(|e| e.to_string())?;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| format!("Choose a new filename: {e}"))?;
        use std::io::Write;
        if let Err(e) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = std::fs::remove_file(path);
            return Err(e.to_string());
        }
        Ok(true)
    })
    .await
}
#[tauri::command]
pub async fn evidence_delete(
    app: tauri::AppHandle,
    workspace_id: String,
    id: String,
) -> Result<bool, String> {
    run(app, move |root| {
        workspace(root, &workspace_id)?.remove_evidence(&id)
    })
    .await
}
#[tauri::command]
pub async fn backup_create(
    app: tauri::AppHandle,
    workspace_id: String,
    include_catalogue: Option<bool>,
) -> Result<bool, String> {
    run(app.clone(), move |root| {
        let Some(path) = app
            .dialog()
            .file()
            .add_filter("CertTally backup", &["zip"])
            .set_file_name("certtally-backup.zip")
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let catalogue = if include_catalogue.unwrap_or(false) {
            Some(
                certtally_storage::templates::TemplateCatalog::open(root)
                    .map_err(|e| e.to_string())?,
            )
        } else {
            None
        };
        workspace(root, &workspace_id)?.backup_with_catalogue(
            &path.into_path().map_err(|e| e.to_string())?,
            catalogue.as_ref(),
        )?;
        Ok(true)
    })
    .await
}
#[derive(Serialize)]
pub struct Restored {
    id: String,
    name: String,
}
#[tauri::command]
pub async fn backup_restore(app: tauri::AppHandle) -> Result<Option<Restored>, String> {
    run(app.clone(), move |root| {
        let Some(path) = app
            .dialog()
            .file()
            .add_filter("CertTally backup", &["zip"])
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        let restored =
            Workspace::restore_backup(root, &path.into_path().map_err(|e| e.to_string())?)?;
        Ok(Some(Restored {
            id: restored.id,
            name: restored.name,
        }))
    })
    .await
}
