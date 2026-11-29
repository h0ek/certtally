use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf, Prefix},
};

const MAX_EXE: u64 = 1024 * 1024 * 1024;
const MAX_JOB: u64 = 128 * 1024;
const HELPER: &str = "certtally-update-helper.exe";
const JOB: &str = "job.json";
const PREFIX: &str = ".windows-update-";

#[link(name = "kernel32")]
extern "system" {
    #[link_name = "GetDriveTypeW"]
    fn get_drive_type(root: *const u16) -> u32;
}

fn plain(path: &Path, directory: bool) -> Result<fs::Metadata, String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|_| format!("Could not inspect {}.", path.display()))?;
    let expected_type = if directory {
        metadata.is_dir()
    } else {
        metadata.is_file()
    };
    if metadata.file_attributes() & 0x400 != 0 || !expected_type {
        return Err(
            "Update paths must be regular files and directories without reparse points.".into(),
        );
    }
    Ok(metadata)
}

fn local_path(path: &Path, directory: bool) -> Result<PathBuf, String> {
    plain(path, directory)?;
    let canonical = fs::canonicalize(path).map_err(|_| "Could not resolve update path.")?;
    let Some(Component::Prefix(prefix)) = canonical.components().next() else {
        return Err("Invalid Windows update path.".into());
    };
    let drive = match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => letter,
        _ => return Err("Updates require a local fixed drive.".into()),
    };
    let root = [u16::from(drive), u16::from(b':'), u16::from(b'\\'), 0];
    if unsafe { get_drive_type(root.as_ptr()) } != 3 {
        return Err("Updates require a local fixed drive.".into());
    }
    for parent in path
        .ancestors()
        .skip(1)
        .chain(canonical.ancestors().skip(1))
    {
        if !parent.as_os_str().is_empty() {
            plain(parent, true)?;
        }
    }
    Ok(canonical)
}

fn executable(path: &Path) -> Result<(File, u64), String> {
    let metadata = plain(path, false)?;
    if path
        .extension()
        .and_then(|s| s.to_str())
        .is_none_or(|s| !s.eq_ignore_ascii_case("exe"))
        || metadata.len() < 64
        || metadata.len() > MAX_EXE
    {
        return Err("Invalid Windows executable size or extension.".into());
    }
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(path)
        .map_err(|_| "Could not open executable for verification.")?;
    let mut magic = [0; 2];
    file.read_exact(&mut magic)
        .map_err(|_| "Could not read executable header.")?;
    if &magic != b"MZ"
        || file
            .metadata()
            .map_err(|_| "Could not inspect executable.")?
            .len()
            != metadata.len()
    {
        return Err("Invalid Windows executable header or size.".into());
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|_| "Could not rewind executable.")?;
    Ok((file, metadata.len()))
}

fn transfer(mut reader: impl Read, mut writer: impl Write, size: u64) -> Result<String, String> {
    let mut hash = Sha256::new();
    let mut count = 0u64;
    let mut buffer = [0; 64 * 1024];
    loop {
        let n = reader
            .read(&mut buffer)
            .map_err(|_| "Could not read executable.")?;
        if n == 0 {
            break;
        }
        if n as u64 > size.saturating_sub(count) {
            return Err("Executable size changed.".into());
        }
        writer
            .write_all(&buffer[..n])
            .map_err(|_| "Could not write executable.")?;
        hash.update(&buffer[..n]);
        count += n as u64;
    }
    if count != size {
        return Err("Executable size changed.".into());
    }
    Ok(hex::encode(hash.finalize()))
}

fn check(file: &mut File, size: u64, hash: &str) -> Result<(), String> {
    file.seek(SeekFrom::Start(0))
        .map_err(|_| "Could not rewind executable.")?;
    if transfer(file, std::io::sink(), size)? != hash {
        return Err("Executable SHA-256 verification failed.".into());
    }
    Ok(())
}

fn mark_internet_origin(path: &Path) -> Result<(), String> {
    let mut stream = path.as_os_str().to_os_string();
    stream.push(":Zone.Identifier");
    let mut file = OpenOptions::new().write(true).create_new(true).open(PathBuf::from(stream)).map_err(|_| "Could not mark downloaded executable as Internet-origin. Use a manual update on a supported filesystem.")?;
    file.write_all(b"[ZoneTransfer]\r\nZoneId=3\r\n")
        .and_then(|()| file.sync_all())
        .map_err(|_| "Could not save executable Internet-origin marker.".into())
}

pub fn running_target(root: &Path) -> Result<PathBuf, String> {
    let root = local_path(root, true)?;
    let target = local_path(
        &std::env::current_exe().map_err(|_| "Running executable unavailable.")?,
        false,
    )?;
    if in_data_directory(&root, &target) {
        return Err("Executable inside application data cannot be replaced.".into());
    }
    executable(&target)?;
    Ok(target)
}

fn in_data_directory(root: &Path, target: &Path) -> bool {
    target.starts_with(root)
        || target.starts_with(root.with_file_name(crate::app_data::LEGACY_DIRECTORY))
}

pub fn prepare_helper(root: &Path, target: &Path, job: &[u8]) -> Result<PathBuf, String> {
    if job.is_empty() || job.len() as u64 > MAX_JOB {
        return Err("Invalid update job size.".into());
    }
    let root = local_path(root, true)?;
    if running_target(&root)?.as_path() != target {
        return Err("Running executable location changed.".into());
    }
    let marker =
        crate::release_trust::download_destination(&root, "certtally-helper-windows-x86_64.exe")?;
    let directory = local_path(
        marker.parent().ok_or("Update directory unavailable.")?,
        true,
    )?;
    let staging = tempfile::Builder::new()
        .prefix(PREFIX)
        .tempdir_in(directory)
        .map_err(|_| "Could not create update helper directory.")?;
    let helper = staging.path().join(HELPER);
    let (source, size) = executable(target)?;
    let mut output = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&helper)
        .map_err(|_| "Could not create update helper.")?;
    let digest = transfer(source, &mut output, size)?;
    check(&mut output, size, &digest)?;
    output
        .sync_all()
        .map_err(|_| "Could not sync update helper.")?;
    drop(output);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(staging.path().join(JOB))
        .map_err(|_| "Could not create update job.")?;
    file.write_all(job)
        .and_then(|()| file.sync_all())
        .map_err(|_| "Could not save update job.")?;
    drop(file);
    let directory = staging.keep();
    Ok(directory.join(HELPER))
}

pub fn take_job(expected_root: &Path) -> Result<(PathBuf, PathBuf, Vec<u8>), String> {
    let helper = local_path(
        &std::env::current_exe().map_err(|_| "Update helper unavailable.")?,
        false,
    )?;
    let directory = helper.parent().ok_or("Invalid update helper directory.")?;
    let downloads = directory
        .parent()
        .ok_or("Invalid update helper directory.")?;
    let trust = downloads
        .parent()
        .ok_or("Invalid update helper directory.")?;
    let root = trust.parent().ok_or("Invalid update helper directory.")?;
    if helper.file_name().and_then(|s| s.to_str()) != Some(HELPER)
        || !directory
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.starts_with(PREFIX))
        || downloads.file_name().and_then(|s| s.to_str()) != Some("downloads")
        || trust.file_name().and_then(|s| s.to_str()) != Some("release-trust")
        || root != local_path(expected_root, true)?
    {
        return Err("Invalid update helper location.".into());
    }
    let path = directory.join(JOB);
    let meta = plain(&path, false)?;
    if meta.len() == 0 || meta.len() > MAX_JOB {
        return Err("Invalid update job size.".into());
    }
    let mut bytes = Vec::new();
    File::open(&path)
        .map_err(|_| "Could not open update job.")?
        .take(MAX_JOB + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read update job.")?;
    if bytes.len() as u64 != meta.len() {
        return Err("Update job changed.".into());
    }
    fs::remove_file(path).map_err(|_| "Could not consume update job.")?;
    Ok((root.to_path_buf(), helper, bytes))
}

pub fn replace(
    root: &Path,
    helper: &Path,
    expected_target: &Path,
    staged: &Path,
    size: u64,
    digest: &str,
) -> Result<PathBuf, String> {
    let target = local_path(expected_target, false)?;
    if target.as_path() != expected_target
        || in_data_directory(root, &target)
        || target.as_path() == helper
    {
        return Err("Unexpected replacement destination.".into());
    }
    let staged = local_path(staged, false)?;
    if target == staged || !staged.starts_with(root.join("release-trust").join("downloads")) {
        return Err("Unexpected staged executable path.".into());
    }
    let parent = target.parent().ok_or("Executable directory unavailable.")?;
    let (source, source_size) = executable(&staged)?;
    if source_size != size {
        return Err("Staged executable size mismatch.".into());
    }
    let mut incoming = tempfile::Builder::new()
        .prefix(".certtally-update-")
        .suffix(".exe")
        .tempfile_in(parent)
        .map_err(|_| "Could not stage replacement next to executable.")?;
    if transfer(source, incoming.as_file_mut(), size)? != digest {
        return Err("Staged executable SHA-256 verification failed.".into());
    }
    check(incoming.as_file_mut(), size, digest)?;
    incoming
        .as_file()
        .sync_all()
        .map_err(|_| "Could not sync replacement executable.")?;
    mark_internet_origin(incoming.path())?;
    let (helper_file, helper_size) = executable(helper)?;
    let previous_digest = transfer(helper_file, std::io::sink(), helper_size)?;
    let (old, old_size) = executable(&target)?;
    if old_size != helper_size {
        return Err("Original executable changed since scheduling.".into());
    }
    let mut backup = tempfile::Builder::new()
        .prefix("certtally-previous-")
        .suffix(".exe")
        .tempfile_in(parent)
        .map_err(|_| "Could not create previous-version copy.")?;
    if transfer(old, backup.as_file_mut(), old_size)? != previous_digest {
        return Err("Original executable changed since scheduling.".into());
    }
    check(backup.as_file_mut(), old_size, &previous_digest)?;
    backup
        .as_file()
        .sync_all()
        .map_err(|_| "Could not sync previous-version copy.")?;
    mark_internet_origin(backup.path())?;
    let (old, current_size) = executable(&target)?;
    if current_size != old_size || transfer(old, std::io::sink(), old_size)? != previous_digest {
        return Err("Original executable changed before replacement.".into());
    }
    let (backup_file, backup_path) = backup
        .keep()
        .map_err(|_| "Could not preserve previous-version copy.")?;
    drop(backup_file);
    incoming.persist(&target).map_err(|_| {
        format!(
            "Executable replacement failed. Previous-version copy: {}",
            backup_path.display()
        )
    })?;
    let (mut installed, installed_size) = executable(&target).map_err(|error| {
        format!(
            "Replacement completed but verification failed: {error} Previous-version copy: {}",
            backup_path.display()
        )
    })?;
    if installed_size != size || check(&mut installed, size, digest).is_err() {
        return Err(format!("Replacement completed but installed file verification failed. Do not start it. Previous-version copy: {}", backup_path.display()));
    }
    Ok(backup_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(path: &Path, fill: u8) -> Vec<u8> {
        let mut bytes = vec![fill; 128];
        bytes[..2].copy_from_slice(b"MZ");
        fs::write(path, &bytes).unwrap();
        bytes
    }

    #[test]
    fn replacement_preserves_original_and_checks_signed_bytes() {
        let directory = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(directory.path()).unwrap();
        let root = base.join("data");
        let downloads = root.join("release-trust").join("downloads");
        fs::create_dir_all(&downloads).unwrap();
        let helper = downloads.join(HELPER);
        let staged = downloads.join("new.exe");
        let target = base.join("old.exe");
        let previous = fixture(&target, 1);
        fixture(&helper, 1);
        let next = fixture(&staged, 2);
        assert!(replace(&root, &helper, &target, &staged, 128, &"0".repeat(64)).is_err());
        assert_eq!(fs::read(&target).unwrap(), previous);
        let hash = hex::encode(Sha256::digest(&next));
        fixture(&target, 3);
        assert!(replace(&root, &helper, &target, &staged, 128, &hash).is_err());
        fixture(&target, 1);
        let backup = replace(&root, &helper, &target, &staged, 128, &hash).unwrap();
        assert_eq!(fs::read(&target).unwrap(), next);
        assert_eq!(fs::read(backup).unwrap(), previous);
        assert_eq!(fs::read(staged).unwrap(), next);
    }
}
