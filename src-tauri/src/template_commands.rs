use certtally_core::templates::{Template, TemplatePack, MAX_PACK_BYTES};
use certtally_storage::templates::{CatalogError, TemplateCatalog};
use serde::Serialize;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
pub async fn template_revisions(app: tauri::AppHandle, id: String) -> Result<Vec<u32>, String> {
    with_catalog(app, move |catalog| catalog.list_revisions(&id)).await
}

async fn with_catalog<T, F>(app: tauri::AppHandle, operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&mut TemplateCatalog) -> Result<T, CatalogError> + Send + 'static,
{
    let root = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut catalog = TemplateCatalog::open(&root)?;
        operation(&mut catalog)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn template_list(app: tauri::AppHandle) -> Result<Vec<(String, u32)>, String> {
    with_catalog(app, |catalog| catalog.list_latest()).await
}

#[tauri::command]
pub async fn template_get(
    app: tauri::AppHandle,
    id: String,
    revision: u32,
) -> Result<Template, String> {
    with_catalog(app, move |catalog| catalog.get(&id, revision)).await
}

#[tauri::command]
pub async fn template_pick(app: tauri::AppHandle) -> Result<Option<TemplatePack>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = app
            .dialog()
            .file()
            .add_filter("JSON templates", &["json"])
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        let path = path.into_path().map_err(|e| e.to_string())?;
        if !std::fs::metadata(&path)
            .map_err(|e| e.to_string())?
            .is_file()
        {
            return Err("Select a regular JSON file.".into());
        }
        let file = File::open(path).map_err(|e| e.to_string())?;
        if !file.metadata().map_err(|e| e.to_string())?.is_file() {
            return Err("Select a regular JSON file.".into());
        }
        let mut bytes = Vec::new();
        file.take((MAX_PACK_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        TemplatePack::from_json(&bytes)
            .map(Some)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
pub struct ImportSummary {
    added: usize,
    unchanged: usize,
}

#[tauri::command]
pub async fn template_import(app: tauri::AppHandle, json: String) -> Result<ImportSummary, String> {
    if json.len() > MAX_PACK_BYTES {
        return Err("Template pack exceeds size limit.".into());
    }
    with_catalog(app, move |catalog| {
        let result = catalog.import_json(json.as_bytes())?;
        Ok(ImportSummary {
            added: result.added,
            unchanged: result.unchanged,
        })
    })
    .await
}

#[tauri::command]
pub async fn template_export(
    app: tauri::AppHandle,
    selection: Vec<(String, u32)>,
) -> Result<bool, String> {
    let bytes = with_catalog(app.clone(), move |catalog| catalog.export_json(&selection)).await?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = app
            .dialog()
            .file()
            .add_filter("JSON templates", &["json"])
            .set_file_name("certtally-templates.json")
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = path.into_path().map_err(|e| e.to_string())?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| format!("Cannot create export (choose a new filename): {e}"))?;
        if let Err(error) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err(error.to_string());
        }
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}
