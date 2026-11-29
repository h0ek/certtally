use certtally_storage::evidence::DraftEvidence;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use tauri_plugin_dialog::DialogExt;

static DRAFTS: LazyLock<Mutex<HashMap<(String, String), DraftEvidence>>> =
    LazyLock::new(Default::default);

#[derive(Serialize)]
pub struct Selection {
    token: String,
    names: Vec<String>,
}

#[tauri::command]
pub async fn draft_evidence_pick(
    app: tauri::AppHandle,
    workspace_id: String,
    kind: String,
) -> Result<Option<Selection>, String> {
    if !matches!(kind.as_str(), "activity" | "certification") {
        return Err("Invalid draft kind.".into());
    }
    let root = tauri::Manager::path(&app)
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        certtally_storage::Workspace::open_existing(&root, &workspace_id)
            .map_err(|e| e.to_string())?;
        let Some(files) = app.dialog().file().blocking_pick_files() else {
            return Ok(None);
        };
        let paths = files
            .into_iter()
            .map(|p| p.into_path().map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        let draft = DraftEvidence::select(&paths)?;
        let selection = Selection {
            token: draft.token.clone(),
            names: draft.names.clone(),
        };
        let mut drafts = DRAFTS.lock().map_err(|_| "Draft storage unavailable.")?;
        let key = (workspace_id, kind);
        if drafts.len() >= 8 && !drafts.contains_key(&key) {
            return Err("Finish an open attachment draft first.".into());
        }
        drafts.insert(key, draft);
        Ok(Some(selection))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn draft_evidence_discard(
    workspace_id: String,
    kind: String,
    token: String,
) -> Result<(), String> {
    let mut drafts = DRAFTS.lock().map_err(|_| "Draft storage unavailable.")?;
    let key = (workspace_id, kind);
    if drafts.get(&key).is_some_and(|d| d.token == token) {
        drafts.remove(&key);
    }
    Ok(())
}

pub fn save<T>(
    workspace: &str,
    kind: &str,
    token: Option<String>,
    create: impl FnOnce(&[PathBuf]) -> Result<T, String>,
) -> Result<T, String> {
    let Some(token) = token else {
        return create(&[]);
    };
    let mut drafts = DRAFTS.lock().map_err(|_| "Draft storage unavailable.")?;
    let key = (workspace.to_owned(), kind.to_owned());
    let draft = drafts
        .get(&key)
        .filter(|d| d.token == token)
        .ok_or("Attachments changed. Select the files again.")?;
    let saved = create(draft.paths())?;
    drafts.remove(&key);
    Ok(saved)
}
