use certtally_storage::{
    activity_transfer::{ActivityPack, ImportResult, MAX_TRANSFER_BYTES},
    reports::{ReportFilters, ReportSnapshot},
    Workspace,
};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::Path,
};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

async fn run<T, F>(app: tauri::AppHandle, workspace_id: String, operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&Workspace) -> Result<T, String> + Send + 'static,
{
    let root = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = crate::m4_commands::OPERATIONS
            .lock()
            .map_err(|_| "Storage operation unavailable.")?;
        let workspace =
            Workspace::open_existing(&root, &workspace_id).map_err(|e| e.to_string())?;
        operation(&workspace)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn save_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|e| format!("Choose a new filename: {e}"))?;
    if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(e.to_string());
    }
    Ok(())
}

async fn save_dialog(
    app: tauri::AppHandle,
    name: String,
    extension: String,
    bytes: Vec<u8>,
) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = app
            .dialog()
            .file()
            .add_filter("CertTally export", &[extension.as_str()])
            .set_file_name(&name)
            .blocking_save_file()
        else {
            return Ok(false);
        };
        save_new(&path.into_path().map_err(|e| e.to_string())?, &bytes)?;
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn report_filtered(
    app: tauri::AppHandle,
    workspace_id: String,
    as_of: String,
    year: Option<u16>,
    filters: ReportFilters,
) -> Result<ReportSnapshot, String> {
    run(app, workspace_id, move |workspace| {
        workspace.filtered_report(&as_of, year, &filters)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilteredExport {
    as_of: String,
    year: Option<u16>,
    format: String,
    section: Option<String>,
    search: String,
    filters: ReportFilters,
}

#[tauri::command]
pub async fn report_filtered_export(
    app: tauri::AppHandle,
    workspace_id: String,
    options: FilteredExport,
) -> Result<bool, String> {
    let extension = options.format.clone();
    let bytes = run(app.clone(), workspace_id, move |workspace| {
        let snapshot = workspace.filtered_report(&options.as_of, options.year, &options.filters)?;
        snapshot.export(&options.format, options.section.as_deref(), &options.search)
    })
    .await?;
    save_dialog(
        app,
        format!("certtally-report.{extension}"),
        extension,
        bytes,
    )
    .await
}

#[derive(Serialize)]
pub struct ActivityPreview {
    pack: ActivityPack,
    result: ImportResult,
}

#[tauri::command]
pub async fn activity_transfer_pick(
    app: tauri::AppHandle,
    workspace_id: String,
) -> Result<Option<ActivityPreview>, String> {
    let dialog_app = app.clone();
    let pack = tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = dialog_app
            .dialog()
            .file()
            .add_filter("Activity JSON or CSV", &["json", "csv"])
            .blocking_pick_file()
        else {
            return Ok::<_, String>(None);
        };
        let path = path.into_path().map_err(|e| e.to_string())?;
        let metadata = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if !metadata.file_type().is_file() || metadata.len() > MAX_TRANSFER_BYTES as u64 {
            return Err("Choose a regular file no larger than 8 MiB.".into());
        }
        let csv = match path
            .extension()
            .and_then(|v| v.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("csv") => true,
            Some("json") => false,
            _ => return Err("Choose a JSON or CSV file.".into()),
        };
        let file = std::fs::File::open(&path).map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        file.take(MAX_TRANSFER_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        Ok(Some(ActivityPack::from_bytes(&bytes, csv)?))
    })
    .await
    .map_err(|e| e.to_string())??;
    let Some(pack) = pack else {
        return Ok(None);
    };
    run(app, workspace_id, move |workspace| {
        let result = workspace.import_activities(&pack, true)?;
        Ok(Some(ActivityPreview { pack, result }))
    })
    .await
}

#[tauri::command]
pub async fn activity_transfer_import(
    app: tauri::AppHandle,
    workspace_id: String,
    pack: ActivityPack,
) -> Result<ImportResult, String> {
    run(app, workspace_id, move |workspace| {
        if serde_json::to_vec(&pack).map_err(|e| e.to_string())?.len() > MAX_TRANSFER_BYTES {
            return Err("Activity data exceeds 8 MiB.".into());
        }
        workspace.import_activities(&pack, false)
    })
    .await
}

#[tauri::command]
pub async fn activity_transfer_export(
    app: tauri::AppHandle,
    workspace_id: String,
    format: Option<String>,
) -> Result<bool, String> {
    let (extension, bytes) = match format.as_deref().unwrap_or("json") {
        "json" => (
            "json",
            run(app.clone(), workspace_id, Workspace::export_activities).await?,
        ),
        "csv" => (
            "csv",
            run(app.clone(), workspace_id, Workspace::export_activities_csv).await?,
        ),
        _ => return Err("Unsupported activity export format.".into()),
    };
    save_dialog(
        app,
        format!("certtally-activities.{extension}"),
        extension.into(),
        bytes,
    )
    .await
}
