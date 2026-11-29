use crate::m4_commands::OPERATIONS;
use certtally_storage::{
    fees::Fee,
    legacy::{self, migration::ImportPreview, LegacyResult},
    templates::TemplateCatalog,
    Workspace,
};
use serde::Serialize;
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
        let _guard = OPERATIONS
            .lock()
            .map_err(|_| "Maintenance operation unavailable.")?;
        operation(&root)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
pub struct CopyResult {
    id: String,
    name: String,
}
#[derive(Serialize)]
pub struct CatalogueResult {
    added: usize,
    unchanged: usize,
}

#[tauri::command]
pub async fn workspace_copy(
    app: tauri::AppHandle,
    workspace_id: String,
) -> Result<CopyResult, String> {
    run(app, move |root| {
        let workspace = Workspace::open_existing(root, &workspace_id).map_err(|e| e.to_string())?;
        let copy = workspace.duplicate(root)?;
        Ok(CopyResult {
            id: copy.id,
            name: copy.name,
        })
    })
    .await
}

#[tauri::command]
pub async fn catalogue_backup(app: tauri::AppHandle) -> Result<bool, String> {
    run(app.clone(), move |root| {
        let Some(path) = app
            .dialog()
            .file()
            .add_filter("Catalogue backup", &["json"])
            .set_file_name("certtally-catalogue.json")
            .blocking_save_file()
        else {
            return Ok(false);
        };
        TemplateCatalog::open(root)
            .map_err(|e| e.to_string())?
            .backup_catalogue(&path.into_path().map_err(|e| e.to_string())?)?;
        Ok(true)
    })
    .await
}

#[tauri::command]
pub async fn catalogue_restore(app: tauri::AppHandle) -> Result<Option<CatalogueResult>, String> {
    run(app.clone(), move |root| {
        let Some(path) = app
            .dialog()
            .file()
            .add_filter("Catalogue or workspace backup", &["json", "zip"])
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        let result = TemplateCatalog::open(root)
            .map_err(|e| e.to_string())?
            .restore_catalogue(&path.into_path().map_err(|e| e.to_string())?)?;
        Ok(Some(CatalogueResult {
            added: result.added,
            unchanged: result.unchanged,
        }))
    })
    .await
}

#[tauri::command]
pub async fn legacy_preview(app: tauri::AppHandle) -> Result<Option<ImportPreview>, String> {
    run(app.clone(), move |root| {
        let Some(path) = app
            .dialog()
            .file()
            .add_filter("CPE Tracker SQLite", &["db", "sqlite", "sqlite3"])
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        legacy::migration::inspect(root, &path.into_path().map_err(|e| e.to_string())?).map(Some)
    })
    .await
}

#[tauri::command]
pub async fn legacy_import(app: tauri::AppHandle) -> Result<Option<LegacyResult>, String> {
    run(app.clone(), move |root| {
        let Some(path) = app
            .dialog()
            .file()
            .add_filter("CPE Tracker SQLite", &["db", "sqlite", "sqlite3"])
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        legacy::import(root, &path.into_path().map_err(|e| e.to_string())?).map(Some)
    })
    .await
}

#[tauri::command]
pub async fn fee_suggestions(
    app: tauri::AppHandle,
    workspace_id: String,
    certification_id: Option<String>,
) -> Result<Vec<Fee>, String> {
    run(app, move |root| {
        Workspace::open_existing(root, &workspace_id)
            .map_err(|e| e.to_string())?
            .fee_suggestions(certification_id.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn fee_schedule_save(
    app: tauri::AppHandle,
    workspace_id: String,
    schedule: certtally_storage::fees::AnnualFeeSchedule,
    isc2_amf: Option<bool>,
) -> Result<usize, String> {
    run(app, move |root| {
        Workspace::open_existing(root, &workspace_id)
            .map_err(|e| e.to_string())?
            .save_membership_schedule(schedule, isc2_amf.unwrap_or(false))
    })
    .await
}

#[tauri::command]
pub async fn workspace_remove_archived(
    app: tauri::AppHandle,
    id: String,
    confirmation: String,
    acknowledged: bool,
) -> Result<certtally_storage::workspace_lifecycle::RemovalResult, String> {
    if !acknowledged {
        return Err("Permanent removal must be explicitly acknowledged.".into());
    }
    run(app, move |root| {
        certtally_storage::workspace_lifecycle::remove_archived(root, &id, &confirmation)
    })
    .await
}

#[tauri::command]
pub async fn workspace_archived_backup(
    app: tauri::AppHandle,
    id: String,
    name: String,
) -> Result<bool, String> {
    let picker = app.clone();
    let path = tauri::async_runtime::spawn_blocking(move || {
        picker
            .dialog()
            .file()
            .add_filter("CertTally backup", &["zip"])
            .set_file_name("certtally-archived-backup.zip")
            .blocking_save_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(path) = path else {
        return Ok(false);
    };
    let destination = path.into_path().map_err(|e| e.to_string())?;
    run(app, move |root| {
        certtally_storage::workspace_lifecycle::backup_archived(root, &id, &name, &destination)?;
        Ok(true)
    })
    .await
}

#[tauri::command]
pub async fn workspace_removal_residues(app: tauri::AppHandle) -> Result<Vec<String>, String> {
    run(app, |root| {
        Ok(
            certtally_storage::workspace_lifecycle::removal_residues(root)?
                .into_iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
        )
    })
    .await
}
