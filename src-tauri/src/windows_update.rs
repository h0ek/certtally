use super::{
    decode_hex, latest_update, remember_release, verify_file, verify_manifest, version_tuple,
    Artifact, UpdateGuard, PIN,
};
use certtally_storage::{app_data::AppDataPaths, release_trust, windows_replace};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    ffi::c_void,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::Manager;

static SCHEDULED: AtomicBool = AtomicBool::new(false);
const WAIT_MS: u32 = 180_000;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Proof {
    pub(super) manifest: Vec<u8>,
    pub(super) signature: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    tag: String,
    proof: Proof,
    target: PathBuf,
    parent: u32,
    created: u64,
}

#[link(name = "kernel32")]
extern "system" {
    #[link_name = "OpenProcess"]
    fn open_process(access: u32, inherit: i32, id: u32) -> *mut c_void;
    #[link_name = "WaitForSingleObject"]
    fn wait_for_single_object(handle: *mut c_void, milliseconds: u32) -> u32;
    #[link_name = "CloseHandle"]
    fn close_handle(handle: *mut c_void) -> i32;
}

#[link(name = "user32")]
extern "system" {
    #[link_name = "MessageBoxW"]
    fn message_box(window: *mut c_void, text: *const u16, title: *const u16, flags: u32) -> i32;
}

fn now() -> Result<u64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|_| "System clock unavailable.".into())
}

fn verify_job(job: &Job) -> Result<(Artifact, String), String> {
    if job.parent == 0
        || job.parent == std::process::id()
        || now()?.checked_sub(job.created).is_none_or(|age| age > 60)
    {
        return Err("Invalid or expired Windows update job. Schedule the update again.".into());
    }
    if !certtally_core::stable_update_available(env!("CARGO_PKG_VERSION"), &job.tag)
        .map_err(|_| "Invalid update version.")?
    {
        return Err("The update is not newer than the running version.".into());
    }
    let key = decode_hex::<32>(PIN.trim())?;
    let manifest = verify_manifest(&key, &job.proof.manifest, &job.proof.signature, &job.tag)?;
    let target = format!("windows-{}", std::env::consts::ARCH);
    let artifact = manifest
        .artifacts
        .into_iter()
        .find(|item| item.target == target)
        .ok_or("No signed artifact for this Windows architecture.")?;
    Ok((artifact, hex::encode(Sha256::digest(&job.proof.manifest))))
}

fn wait_for_parent(pid: u32) -> Result<(), String> {
    let handle = unsafe { open_process(0x0010_0000, 0, pid) };
    if handle.is_null() {
        return Err(
            "Could not wait for the original CertTally process. Schedule the update again.".into(),
        );
    }
    let result = unsafe { wait_for_single_object(handle, WAIT_MS) };
    unsafe {
        close_handle(handle);
    }
    if result != 0 {
        return Err("CertTally did not close in time. No replacement was attempted.".into());
    }
    Ok(())
}

fn execute_job() -> Result<String, String> {
    let paths = AppDataPaths::resolve()?;
    let (root, helper, bytes) = windows_replace::take_job(paths.current())?;
    let job: Job = serde_json::from_slice(&bytes).map_err(|_| "Invalid Windows update job.")?;
    let (artifact, digest) = verify_job(&job)?;
    wait_for_parent(job.parent)?;
    let _locks = paths.prepare()?;
    release_trust::observe_release(&root, version_tuple(&job.tag)?, Some(&digest))?;
    let staged = release_trust::download_destination(&root, &artifact.filename)?;
    verify_file(&staged, &artifact)?;
    let backup = windows_replace::replace(
        &root,
        &helper,
        &job.target,
        &staged,
        artifact.size,
        &artifact.sha256,
    )?;
    Ok(format!("CertTally updated to {}.\n\nReopen the original executable:\n{}\n\nPrevious version:\n{}\n\nIf startup fails, close CertTally and manually restore the previous file. Keep profile backups separately.", job.tag, job.target.display(), backup.display()))
}

pub(super) fn run_helper() {
    let (message, flags) = match execute_job() {
        Ok(message) => (message, 0x40),
        Err(error) => (format!("Windows update did not complete successfully.\n\n{error}\n\nDo not discard previous-version copies or verified downloads."), 0x10),
    };
    let text: Vec<u16> = message.encode_utf16().chain([0]).collect();
    let title: Vec<u16> = "CertTally update".encode_utf16().chain([0]).collect();
    unsafe {
        message_box(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), flags);
    }
}

pub(super) fn install_target(app: &tauri::AppHandle) -> Result<Option<String>, String> {
    if SCHEDULED.load(Ordering::Acquire) {
        return Ok(None);
    }
    let root = app
        .path()
        .app_data_dir()
        .map_err(|_| "Application data directory unavailable.")?;
    let target = windows_replace::running_target(&root)?;
    Ok(Some(
        target
            .into_os_string()
            .into_string()
            .map_err(|_| "Executable path is not valid UTF-8.")?,
    ))
}

pub(super) async fn schedule(
    app: tauri::AppHandle,
    tag: String,
    target: String,
) -> Result<(), String> {
    let _guard = UpdateGuard::acquire()?;
    if SCHEDULED.load(Ordering::Acquire) {
        return Err("An update has already been scheduled. Close CertTally.".into());
    }
    let update = latest_update(&app).await?;
    if update.latest != tag {
        return Err("The advertised release changed. Check for updates again.".into());
    }
    let artifact = update
        .artifact
        .ok_or("No newer verified release available.")?;
    let digest = update
        .manifest_digest
        .ok_or("Verified manifest digest unavailable.")?;
    let proof = update.proof.ok_or("Signed manifest unavailable.")?;
    let root = app
        .path()
        .app_data_dir()
        .map_err(|_| "Application data directory unavailable.")?;
    let staged = release_trust::download_destination(&root, &artifact.filename)?;
    remember_release(&app, &tag, Some(digest)).await?;
    tauri::async_runtime::spawn_blocking(move || {
        let destination = windows_replace::running_target(&root)?;
        if destination.to_str() != Some(target.as_str()) {
            return Err("Executable location changed. Check for updates again.".into());
        }
        verify_file(&staged, &artifact)?;
        let job = Job {
            tag,
            proof,
            target: destination.clone(),
            parent: std::process::id(),
            created: now()?,
        };
        let bytes = serde_json::to_vec(&job).map_err(|_| "Could not encode update job.")?;
        let helper = windows_replace::prepare_helper(&root, &destination, &bytes)?;
        let directory = helper
            .parent()
            .ok_or("Update helper directory unavailable.")?;
        let _child = Command::new(&helper)
            .arg("--internal-windows-update")
            .current_dir(directory)
            .spawn()
            .map_err(|_| {
                "Could not start the Windows update helper. No replacement was attempted."
            })?;
        Ok::<(), String>(())
    })
    .await
    .map_err(|_| "Windows update scheduling worker failed.")??;
    SCHEDULED.store(true, Ordering::Release);
    Ok(())
}
