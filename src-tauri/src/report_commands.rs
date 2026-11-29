use certtally_storage::{demo, reports::ReportSnapshot, Workspace};
use serde::Serialize;
use std::{io::Write, path::Path};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

async fn run<T, F>(app: tauri::AppHandle, operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&Path) -> Result<T, String> + Send + 'static,
{
    let root = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = crate::m4_commands::OPERATIONS
            .lock()
            .map_err(|_| "Storage operation unavailable.")?;
        operation(&root)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn report_snapshot(
    app: tauri::AppHandle,
    workspace_id: String,
    as_of: String,
    year: Option<u16>,
    overview_only: bool,
) -> Result<ReportSnapshot, String> {
    run(app, move |root| {
        Workspace::open_existing(root, &workspace_id)
            .map_err(|e| e.to_string())?
            .report_snapshot(&as_of, year, overview_only)
    })
    .await
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportOptions {
    as_of: String,
    year: Option<u16>,
    format: String,
    section: Option<String>,
    search: String,
}

#[tauri::command]
pub async fn report_export(
    app: tauri::AppHandle,
    workspace_id: String,
    options: ExportOptions,
) -> Result<bool, String> {
    let data = run(app.clone(), move |root| {
        let snapshot = Workspace::open_existing(root, &workspace_id)
            .map_err(|e| e.to_string())?
            .report_snapshot(&options.as_of, options.year, false)?;
        let bytes =
            snapshot.export(&options.format, options.section.as_deref(), &options.search)?;
        Ok((options.format, bytes))
    })
    .await?;
    tauri::async_runtime::spawn_blocking(move || {
        let (extension, bytes) = data;
        let name = format!("certtally-report.{extension}");
        let Some(path) = app
            .dialog()
            .file()
            .add_filter("Report", &[extension.as_str()])
            .set_file_name(&name)
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = path.into_path().map_err(|e| e.to_string())?;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&path)
            .map_err(|e| format!("Choose a new filename: {e}"))?;
        if let Err(e) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = std::fs::remove_file(path);
            return Err(e.to_string());
        }
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
pub struct DemoEntry {
    id: String,
    name: String,
}

#[tauri::command]
pub async fn demo_create(app: tauri::AppHandle, as_of: String) -> Result<DemoEntry, String> {
    run(app, move |root| {
        let created = demo::create_demo(root, &as_of)?;
        Ok(DemoEntry {
            id: created.id,
            name: created.name,
        })
    })
    .await
}
