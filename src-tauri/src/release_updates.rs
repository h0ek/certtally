use certtally_core::stable_update_available;
use certtally_storage::release_trust::{self, ReleaseVersion};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

const API: &str = "https://api.github.com/repos/h0ek/certtally/releases/latest";
const BASE: &str = "https://github.com/h0ek/certtally/releases/download";
const PIN: &str = include_str!("../../release/trust/update-public-key.hex");
const CONTEXT: &[u8] = b"CertTally release manifest v1\0";
const MAX_MANIFEST: usize = 16 * 1024;
const MAX_ARTIFACT: u64 = 1024 * 1024 * 1024;
const MANIFEST: &str = "certtally-release.json";
const SIGNATURE: &str = "certtally-release.sig";
#[cfg(windows)]
#[path = "windows_update.rs"]
mod windows_update;

static UPDATE_BUSY: AtomicBool = AtomicBool::new(false);

struct UpdateGuard;

impl UpdateGuard {
    fn acquire() -> Result<Self, String> {
        UPDATE_BUSY
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map_err(|_| "An update operation is already running.".to_owned())?;
        Ok(Self)
    }
}

impl Drop for UpdateGuard {
    fn drop(&mut self) {
        UPDATE_BUSY.store(false, Ordering::Release);
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Artifact {
    target: String,
    filename: String,
    size: u64,
    sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_version: u32,
    tag: String,
    artifacts: Vec<Artifact>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    available: bool,
    latest: String,
    artifact: Option<Artifact>,
    #[serde(skip_serializing)]
    manifest_digest: Option<String>,
    #[cfg(windows)]
    #[serde(skip_serializing)]
    proof: Option<windows_update::Proof>,
}

fn decode_hex<const N: usize>(value: &str) -> Result<[u8; N], String> {
    if value.len() != N * 2
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("Invalid release signing material or digest.".into());
    }
    let mut output = [0; N];
    hex::decode_to_slice(value, &mut output)
        .map_err(|_| "Invalid release signing material or digest.".to_owned())?;
    Ok(output)
}

fn version_from_tag(tag: &str) -> Result<&str, String> {
    let invalid = || "Expected a canonical stable release tag vMAJOR.MINOR.PATCH.".to_owned();
    let version = tag.strip_prefix('v').ok_or_else(invalid)?;
    let parts: Vec<_> = version.split('.').collect();
    if parts.len() != 3
        || parts.iter().any(|part| {
            part.is_empty()
                || !part.bytes().all(|b| b.is_ascii_digit())
                || (part.len() > 1 && part.starts_with('0'))
                || part.parse::<u32>().is_err()
        })
    {
        return Err(invalid());
    }
    Ok(version)
}

fn expected_name(version: &str, target: &str) -> Option<String> {
    match target {
        "linux-x86_64" => Some(format!("certtally-{version}-linux-x86_64.AppImage")),
        "windows-x86_64" => Some(format!("certtally-{version}-windows-x86_64.exe")),
        _ => None,
    }
}

fn verify_manifest(
    key: &[u8; 32],
    bytes: &[u8],
    signature: &[u8],
    expected_tag: &str,
) -> Result<Manifest, String> {
    if bytes.len() > MAX_MANIFEST || signature.len() > 130 {
        return Err("Release manifest or signature exceeds size limit.".into());
    }
    let raw = std::str::from_utf8(signature).map_err(|_| "Invalid release signature encoding.")?;
    let signature = decode_hex::<64>(raw.trim())?;
    let message = [CONTEXT, bytes].concat();
    UnparsedPublicKey::new(&ED25519, key)
        .verify(&message, &signature)
        .map_err(|_| {
            "Release signature verification failed. Do not install this update.".to_owned()
        })?;
    let manifest: Manifest =
        serde_json::from_slice(bytes).map_err(|_| "Invalid signed release manifest.")?;
    let version = version_from_tag(expected_tag)?;
    if manifest.schema_version != 1 || manifest.tag != expected_tag || manifest.artifacts.len() != 2
    {
        return Err("Signed release manifest does not match the selected release.".into());
    }
    for target in ["linux-x86_64", "windows-x86_64"] {
        let mut matches = manifest
            .artifacts
            .iter()
            .filter(|item| item.target == target);
        let item = matches.next().ok_or("Missing signed release artifact.")?;
        if matches.next().is_some()
            || expected_name(version, target).as_deref() != Some(item.filename.as_str())
            || item.size == 0
            || item.size > MAX_ARTIFACT
        {
            return Err("Invalid signed release artifact metadata.".into());
        }
        decode_hex::<32>(&item.sha256)?;
    }
    Ok(manifest)
}

fn release_redirect(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && url.port_or_known_default() == Some(443)
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && matches!(
            url.host_str(),
            Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com")
        )
}

fn client(assets: bool) -> Result<reqwest::Client, String> {
    let policy = if assets {
        reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() <= 4 && release_redirect(attempt.url()) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        })
    } else {
        reqwest::redirect::Policy::none()
    };
    reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(20))
        .redirect(policy)
        .user_agent(concat!("CertTally/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| "Could not initialize release connection.".into())
}

async fn fetch(
    client: &reqwest::Client,
    url: &str,
    limit: usize,
    api: bool,
) -> Result<Vec<u8>, String> {
    let mut request = client.get(url);
    if api {
        request = request.header("Accept", "application/vnd.github+json");
    }
    let unavailable = || "Official release metadata unavailable. Try again later.".to_owned();
    let mut response = request.send().await.map_err(|_| unavailable())?;
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|len| len > limit as u64)
    {
        return Err(unavailable());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
        if chunk.len() > limit.saturating_sub(bytes.len()) {
            return Err("Release metadata exceeds size limit.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn version_tuple(tag: &str) -> Result<ReleaseVersion, String> {
    let version = version_from_tag(tag)?;
    let mut parts = version.split('.').map(str::parse::<u32>);
    let invalid = || "Invalid release version.".to_owned();
    let mut next = || parts.next().ok_or_else(invalid)?.map_err(|_| invalid());
    Ok((next()?, next()?, next()?))
}

async fn remember_release(
    app: &tauri::AppHandle,
    tag: &str,
    digest: Option<String>,
) -> Result<(), String> {
    let root = app
        .path()
        .app_data_dir()
        .map_err(|_| "Release trust path unavailable.")?;
    let version = version_tuple(tag)?;
    tauri::async_runtime::spawn_blocking(move || {
        release_trust::observe_release(&root, version, digest.as_deref())
    })
    .await
    .map_err(|_| "Release trust worker failed.".to_owned())?
}

async fn latest_update(app: &tauri::AppHandle) -> Result<UpdateStatus, String> {
    let bytes = fetch(&client(false)?, API, 1024 * 1024, true).await?;
    let release: Release =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid GitHub release metadata.")?;
    if release.draft || release.prerelease {
        return Err("No stable release metadata available.".into());
    }
    version_from_tag(&release.tag_name)?;
    let available = stable_update_available(env!("CARGO_PKG_VERSION"), &release.tag_name)
        .map_err(|_| "Invalid release version.")?;
    if !available {
        remember_release(app, &release.tag_name, None).await?;
        return Ok(UpdateStatus {
            available: false,
            latest: release.tag_name,
            artifact: None,
            manifest_digest: None,
            #[cfg(windows)]
            proof: None,
        });
    }
    if PIN.trim() == "UNCONFIGURED" {
        return Err("A newer release is advertised, but the update signing key is not configured in this build. No update was verified.".into());
    }
    let key = decode_hex::<32>(PIN.trim())?;
    let client = client(true)?;
    let base = format!("{BASE}/{}", release.tag_name);
    let bytes = fetch(&client, &format!("{base}/{MANIFEST}"), MAX_MANIFEST, false).await?;
    let signature = fetch(&client, &format!("{base}/{SIGNATURE}"), 130, false).await?;
    let manifest = verify_manifest(&key, &bytes, &signature, &release.tag_name)?;
    let digest = hex::encode(Sha256::digest(&bytes));
    remember_release(app, &release.tag_name, Some(digest.clone())).await?;
    let target = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let artifact = manifest
        .artifacts
        .into_iter()
        .find(|item| item.target == target)
        .ok_or("This release does not support your platform or architecture.")?;
    Ok(UpdateStatus {
        available: true,
        latest: release.tag_name,
        artifact: Some(artifact),
        manifest_digest: Some(digest),
        #[cfg(windows)]
        proof: Some(windows_update::Proof {
            manifest: bytes,
            signature,
        }),
    })
}

fn verify_file(path: &Path, artifact: &Artifact) -> Result<(), String> {
    let invalid = || "Selected file does not match the signed release artifact.".to_owned();
    if path.file_name().and_then(|name| name.to_str()) != Some(artifact.filename.as_str()) {
        return Err(invalid());
    }
    let metadata =
        std::fs::symlink_metadata(path).map_err(|_| "Could not inspect selected file.")?;
    if !metadata.is_file() || metadata.len() != artifact.size {
        return Err(invalid());
    }
    let file = File::open(path).map_err(|_| "Could not open selected file.")?;
    let metadata = file
        .metadata()
        .map_err(|_| "Could not inspect selected file.")?;
    if !metadata.is_file() || metadata.len() != artifact.size {
        return Err(invalid());
    }
    verify_reader(file, artifact)
}

fn verify_reader(mut file: impl Read, artifact: &Artifact) -> Result<(), String> {
    let invalid = || "Selected file does not match the signed release artifact.".to_owned();
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|_| "Could not read selected file.")?;
        if count == 0 {
            break;
        }
        total += count as u64;
        if total > artifact.size {
            return Err(invalid());
        }
        hash.update(&buffer[..count]);
    }
    if total != artifact.size || hex::encode(hash.finalize()) != artifact.sha256 {
        return Err(invalid());
    }
    Ok(())
}

#[tauri::command]
pub async fn check_update(app: tauri::AppHandle) -> Result<UpdateStatus, String> {
    let _guard = UpdateGuard::acquire()?;
    latest_update(&app).await
}

#[tauri::command]
pub fn open_release_page(tag: String) -> Result<(), String> {
    version_from_tag(&tag)?;
    tauri_plugin_opener::open_url(
        format!("https://github.com/h0ek/certtally/releases/tag/{tag}"),
        None::<&str>,
    )
    .map_err(|_| "Could not open your browser.".to_owned())
}

#[tauri::command]
pub async fn verify_update_file(
    app: tauri::AppHandle,
    tag: String,
) -> Result<Option<String>, String> {
    let _guard = UpdateGuard::acquire()?;
    let update = latest_update(&app).await?;
    if update.latest != tag {
        return Err("The advertised release changed. Check for updates again.".into());
    }
    let artifact = update
        .artifact
        .ok_or("No newer verified release available.")?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = app
            .dialog()
            .file()
            .add_filter("CertTally release", &["AppImage", "exe"])
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        let path = path
            .into_path()
            .map_err(|_| "Selected file path is unavailable.")?;
        verify_file(&path, &artifact)?;
        Ok(Some(artifact.filename))
    })
    .await
    .map_err(|_| "Release verification worker failed.".to_owned())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadResult {
    filename: String,
    directory: String,
    reused: bool,
}

#[tauri::command]
pub async fn download_update(app: tauri::AppHandle, tag: String) -> Result<DownloadResult, String> {
    let _guard = UpdateGuard::acquire()?;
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
    let root = app
        .path()
        .app_data_dir()
        .map_err(|_| "Update staging path unavailable.")?;
    let destination = release_trust::download_destination(&root, &artifact.filename)?;
    let directory = destination
        .parent()
        .ok_or("Invalid update staging path.")?
        .to_string_lossy()
        .into_owned();
    let reused = destination
        .try_exists()
        .map_err(|_| "Could not inspect staged update.")?;
    if reused {
        let path = destination.clone();
        let expected = artifact.clone();
        tauri::async_runtime::spawn_blocking(move || verify_file(&path, &expected))
            .await
            .map_err(|_| "Release verification worker failed.")??;
        remember_release(&app, &tag, Some(digest)).await?;
    } else {
        let mut temporary = release_trust::temporary_download(&destination)?;
        let url = format!("{BASE}/{tag}/{}", artifact.filename);
        let mut response = client(true)?
            .get(url.as_str())
            .timeout(Duration::from_secs(900))
            .send()
            .await
            .map_err(|_| "Update download failed.")?;
        if response.status() != reqwest::StatusCode::OK
            || response
                .content_length()
                .is_some_and(|size| size != artifact.size)
        {
            return Err("Update response does not match signed artifact size.".into());
        }
        let mut hash = Sha256::new();
        let mut total = 0u64;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "Update download interrupted.")?
        {
            if chunk.len() as u64 > artifact.size.saturating_sub(total) {
                return Err("Update exceeds signed artifact size.".into());
            }
            temporary
                .write_all(&chunk)
                .map_err(|_| "Could not write temporary update file.")?;
            hash.update(&chunk);
            total += chunk.len() as u64;
        }
        if total != artifact.size || hex::encode(hash.finalize()) != artifact.sha256 {
            return Err("Downloaded update failed size or SHA-256 verification.".into());
        }
        let expected = artifact.clone();
        let temporary = tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
            temporary
                .as_file()
                .sync_all()
                .map_err(|_| "Could not sync temporary update file.")?;
            let file = temporary
                .reopen()
                .map_err(|_| "Could not reopen temporary update file.")?;
            verify_reader(file, &expected)?;
            Ok(temporary)
        })
        .await
        .map_err(|_| "Update verification worker failed.")??;
        remember_release(&app, &tag, Some(digest)).await?;
        temporary
            .persist_noclobber(&destination)
            .map_err(|_| "Could not publish verified update without replacing an existing file.")?;
    }
    Ok(DownloadResult {
        filename: artifact.filename,
        directory,
        reused,
    })
}

#[cfg(target_os = "linux")]
static APPIMAGE_REPLACED: AtomicBool = AtomicBool::new(false);

#[tauri::command]
pub fn appimage_install_target(app: tauri::AppHandle) -> Result<Option<String>, String> {
    #[cfg(target_os = "linux")]
    {
        if APPIMAGE_REPLACED.load(Ordering::Acquire) {
            return Ok(None);
        }
        let root = app
            .path()
            .app_data_dir()
            .map_err(|_| "Application data directory unavailable.")?;
        if std::env::var_os("APPIMAGE").is_none() {
            return Ok(None);
        }
        let path = certtally_storage::appimage_replace::running_target(&root)?;
        Ok(Some(
            path.into_os_string()
                .into_string()
                .map_err(|_| "AppImage path is not valid UTF-8.")?,
        ))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        Ok(None)
    }
}

#[tauri::command]
pub async fn install_appimage_update(
    app: tauri::AppHandle,
    tag: String,
    target: String,
) -> Result<serde_json::Value, String> {
    #[cfg(target_os = "linux")]
    {
        let _guard = UpdateGuard::acquire()?;
        if APPIMAGE_REPLACED.load(Ordering::Acquire) {
            return Err("An update has already been installed. Close and reopen CertTally.".into());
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
        let root = app
            .path()
            .app_data_dir()
            .map_err(|_| "Application data directory unavailable.")?;
        let staged = release_trust::download_destination(&root, &artifact.filename)?;
        remember_release(&app, &tag, Some(digest)).await?;
        let result = tauri::async_runtime::spawn_blocking(move || {
            certtally_storage::appimage_replace::install(
                &root,
                &target,
                &staged,
                artifact.size,
                &artifact.sha256,
            )
        })
        .await
        .map_err(|_| "AppImage replacement worker failed.")??;
        APPIMAGE_REPLACED.store(true, Ordering::Release);
        serde_json::to_value(result).map_err(|_| "AppImage was replaced, but the result could not be displayed. Close and reopen CertTally.".into())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (app, tag, target);
        Err("In-place replacement is only available for Linux AppImage. Close CertTally before manually replacing the Windows executable.".into())
    }
}

#[cfg(windows)]
pub fn run_windows_update_helper() {
    windows_update::run_helper();
}

#[tauri::command]
pub fn windows_install_target(app: tauri::AppHandle) -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        windows_update::install_target(&app)
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        Ok(None)
    }
}

#[tauri::command]
pub async fn install_windows_update(
    app: tauri::AppHandle,
    tag: String,
    target: String,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows_update::schedule(app, tag, target).await
    }
    #[cfg(not(windows))]
    {
        let _ = (app, tag, target);
        Err("Windows EXE installation is unavailable on this platform.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    #[test]
    fn signed_manifest_matches_exact_tag_and_targets() {
        let key = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let pin: [u8; 32] = key.public_key().as_ref().try_into().unwrap();
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/release-signature-vector.json"))
                .unwrap();
        let bytes = fixture["manifest"].as_str().unwrap().as_bytes().to_vec();
        let signature = hex::encode(key.sign(&[CONTEXT, &bytes].concat()).as_ref());
        assert_eq!(hex::encode(pin), fixture["pin"].as_str().unwrap());
        assert_eq!(signature, fixture["signature"].as_str().unwrap());
        assert!(verify_manifest(&pin, &bytes, signature.as_bytes(), "v1.0.0").is_ok());
        assert!(verify_manifest(&pin, &bytes, signature.as_bytes(), "v1.0.1").is_err());
        let mut tampered = bytes.clone();
        tampered.push(b' ');
        assert!(verify_manifest(&pin, &tampered, signature.as_bytes(), "v1.0.0").is_err());
        assert!(verify_manifest(&[9; 32], &bytes, signature.as_bytes(), "v1.0.0").is_err());
    }

    #[test]
    fn file_content_must_match_size_and_digest() {
        let artifact = Artifact {
            target: "linux-x86_64".into(),
            filename: "certtally-1.0.0-linux-x86_64.AppImage".into(),
            size: 3,
            sha256: hex::encode(Sha256::digest(b"abc")),
        };
        assert!(verify_reader(&b"abc"[..], &artifact).is_ok());
        for bytes in [&b"abd"[..], &b"ab"[..], &b"abcd"[..]] {
            assert!(verify_reader(bytes, &artifact).is_err());
        }
    }

    #[test]
    fn tags_and_redirects_are_restricted() {
        for tag in [
            "1.0.0",
            "v01.0.0",
            "v1.0.0-rc.1",
            "v1.0.0+build",
            "v1.0/0",
            "v4294967296.0.0",
        ] {
            assert!(version_from_tag(tag).is_err());
        }
        assert!(version_from_tag("v1.10.0").is_ok());
        assert_eq!(version_tuple("v1.10.0").unwrap(), (1, 10, 0));
        assert!(version_tuple("v1.9.99").unwrap() < version_tuple("v1.10.0").unwrap());
        for url in [
            "http://release-assets.githubusercontent.com/x",
            "https://release-assets.githubusercontent.com.evil.example/x",
            "https://user@release-assets.githubusercontent.com/x",
            "https://objects.githubusercontent.com:8443/x",
            "https://github.com/other/repo",
        ] {
            assert!(!release_redirect(&reqwest::Url::parse(url).unwrap()));
        }
        assert!(release_redirect(
            &reqwest::Url::parse("https://release-assets.githubusercontent.com/x?token=example")
                .unwrap()
        ));
    }
}
