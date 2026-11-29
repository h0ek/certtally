use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, Metadata},
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

const MAX_IMAGE: u64 = 1024 * 1024 * 1024;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Replacement {
    pub target: String,
    pub backup: String,
    pub warning: Option<String>,
}

fn same_file(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev()
        && a.ino() == b.ino()
        && a.len() == b.len()
        && a.mtime() == b.mtime()
        && a.mtime_nsec() == b.mtime_nsec()
        && a.ctime() == b.ctime()
        && a.ctime_nsec() == b.ctime_nsec()
}

fn image_metadata(metadata: &Metadata, owner: u32) -> bool {
    metadata.is_file()
        && metadata.uid() == owner
        && metadata.nlink() == 1
        && metadata.mode() & 0o7022 == 0
        && metadata.len() >= 11
        && metadata.len() <= MAX_IMAGE
}

fn image_header(file: &mut File) -> Result<(), String> {
    let mut header = [0; 11];
    file.read_exact(&mut header)
        .map_err(|_| "Could not read AppImage header.")?;
    if &header[..4] != b"\x7fELF" || &header[8..] != b"AI\x02" {
        return Err("Expected a type-2 AppImage.".into());
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|_| "Could not rewind AppImage.")?;
    Ok(())
}

fn safe_directory(path: &Path, owner: u32) -> Result<Metadata, String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|_| "Could not inspect AppImage directory.")?;
    if !metadata.is_dir() || metadata.uid() != owner || metadata.mode() & 0o022 != 0 {
        return Err(
            "AppImage directory must be owned by you and not writable by other users.".into(),
        );
    }
    Ok(metadata)
}

fn open_image(path: &Path, owner: u32) -> Result<(File, Metadata), String> {
    let expected = fs::symlink_metadata(path).map_err(|_| "Could not inspect AppImage file.")?;
    if !image_metadata(&expected, owner) {
        return Err("AppImage must be a regular, privately owned file without links or special permissions.".into());
    }
    let mut file = File::open(path).map_err(|_| "Could not open AppImage file.")?;
    let actual = file
        .metadata()
        .map_err(|_| "Could not inspect opened AppImage.")?;
    if !image_metadata(&actual, owner) || !same_file(&expected, &actual) {
        return Err("AppImage changed while opening it.".into());
    }
    image_header(&mut file)?;
    Ok((file, actual))
}

fn owner(root: &Path) -> Result<u32, String> {
    let metadata =
        fs::symlink_metadata(root).map_err(|_| "Application data directory unavailable.")?;
    if !metadata.is_dir() || metadata.uid() == 0 || metadata.mode() & 0o022 != 0 {
        return Err(
            "AppImage installation requires a private non-root application data directory.".into(),
        );
    }
    Ok(metadata.uid())
}

fn validate_target(path: &Path, owner: u32) -> Result<(File, Metadata), String> {
    if !path.is_absolute()
        || path.extension().and_then(|value| value.to_str()) != Some("AppImage")
        || fs::canonicalize(path).map_err(|_| "AppImage path unavailable.")? != path
    {
        return Err(
            "AppImage installation requires a canonical, non-linked .AppImage path.".into(),
        );
    }
    let parent = path.parent().ok_or("AppImage directory unavailable.")?;
    safe_directory(parent, owner)?;
    let (file, metadata) = open_image(path, owner)?;
    if metadata.mode() & 0o100 == 0 {
        return Err("AppImage is not executable by its owner.".into());
    }
    Ok((file, metadata))
}

pub fn running_target(root: &Path) -> Result<PathBuf, String> {
    let target = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .ok_or("Run the AppImage to enable in-place updates.")?;
    let appdir = std::env::var_os("APPDIR")
        .map(PathBuf::from)
        .ok_or("AppImage runtime directory unavailable.")?;
    let appdir = fs::canonicalize(appdir).map_err(|_| "AppImage runtime directory unavailable.")?;
    let executable = std::env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|_| "Running executable unavailable.")?;
    if !executable.starts_with(&appdir) || executable == appdir || appdir == Path::new("/") {
        return Err("Running executable is not inside the AppImage runtime directory.".into());
    }
    validate_target(&target, owner(root)?)?;
    Ok(target)
}

fn copy_checked(
    mut source: &File,
    destination: &mut File,
    expected_size: u64,
) -> Result<String, String> {
    let mut buffer = [0u8; 64 * 1024];
    let mut size = 0u64;
    let mut hash = Sha256::new();
    loop {
        let count = source
            .read(&mut buffer)
            .map_err(|_| "Could not read AppImage.")?;
        if count == 0 {
            break;
        }
        if count as u64 > expected_size.saturating_sub(size) {
            return Err("AppImage size changed during copying.".into());
        }
        destination
            .write_all(&buffer[..count])
            .map_err(|_| "Could not write temporary AppImage.")?;
        hash.update(&buffer[..count]);
        size += count as u64;
    }
    if size != expected_size {
        return Err("AppImage size changed during copying.".into());
    }
    Ok(hex::encode(hash.finalize()))
}

fn verify_copy(file: &File, size: u64, digest: &str) -> Result<(), String> {
    let mut reader = file
        .try_clone()
        .map_err(|_| "Could not reopen copied AppImage.")?;
    reader
        .seek(SeekFrom::Start(0))
        .map_err(|_| "Could not rewind copied AppImage.")?;
    let mut buffer = [0u8; 64 * 1024];
    let mut total = 0u64;
    let mut hash = Sha256::new();
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|_| "Could not verify copied AppImage.")?;
        if count == 0 {
            break;
        }
        if count as u64 > size.saturating_sub(total) {
            return Err("Copied AppImage size mismatch.".into());
        }
        total += count as u64;
        hash.update(&buffer[..count]);
    }
    if total != size || hex::encode(hash.finalize()) != digest {
        return Err("Copied AppImage failed SHA-256 verification.".into());
    }
    Ok(())
}

fn replace(
    target: &Path,
    staged: &Path,
    owner: u32,
    size: u64,
    digest: &str,
) -> Result<Replacement, String> {
    let (original, old) = validate_target(target, owner)?;
    let parent = target.parent().ok_or("AppImage directory unavailable.")?;
    let directory = File::open(parent).map_err(|_| "Could not open AppImage directory.")?;
    let (source, new) = open_image(staged, owner)?;
    if same_file(&old, &new) || new.len() != size || size > MAX_IMAGE {
        return Err("Invalid staged AppImage size or identity.".into());
    }
    let mut incoming = tempfile::Builder::new()
        .prefix(".certtally-update-")
        .tempfile_in(parent)
        .map_err(|_| "Could not stage replacement next to AppImage.")?;
    if copy_checked(&source, incoming.as_file_mut(), size)? != digest {
        return Err("Staged AppImage failed SHA-256 verification.".into());
    }
    verify_copy(incoming.as_file(), size, digest)?;
    let mode = old.mode() & 0o755;
    incoming
        .as_file()
        .set_permissions(fs::Permissions::from_mode(mode))
        .map_err(|_| "Could not set replacement permissions.")?;
    incoming
        .as_file()
        .sync_all()
        .map_err(|_| "Could not sync replacement AppImage.")?;
    let mut backup = tempfile::Builder::new()
        .prefix(".certtally-previous-")
        .suffix(".AppImage")
        .tempfile_in(parent)
        .map_err(|_| "Could not create rollback copy.")?;
    let backup_digest = copy_checked(&original, backup.as_file_mut(), old.len())?;
    verify_copy(backup.as_file(), old.len(), &backup_digest)?;
    backup
        .as_file()
        .set_permissions(fs::Permissions::from_mode(0o700))
        .map_err(|_| "Could not set rollback copy permissions.")?;
    backup
        .as_file()
        .sync_all()
        .map_err(|_| "Could not sync rollback copy.")?;
    let current = fs::symlink_metadata(target).map_err(|_| "Original AppImage disappeared.")?;
    if !same_file(&old, &current) || !image_metadata(&current, owner) {
        return Err("Original AppImage changed before replacement.".into());
    }
    let (_, backup_path) = backup
        .keep()
        .map_err(|_| "Could not preserve rollback copy.")?;
    let fail = |message: &str| {
        format!(
            "{message} Original AppImage was not replaced. Rollback copy: {}",
            backup_path.display()
        )
    };
    directory
        .sync_all()
        .map_err(|_| fail("Could not sync rollback directory."))?;
    let current =
        fs::symlink_metadata(target).map_err(|_| fail("Original AppImage disappeared."))?;
    if !same_file(&old, &current) || !image_metadata(&current, owner) {
        return Err(fail("Original AppImage changed before replacement."));
    }
    incoming
        .persist(target)
        .map_err(|_| fail("Atomic AppImage replacement failed."))?;
    let warning = directory.sync_all().err().map(|_| "Replacement completed, but directory sync failed. Preserve the rollback copy and check the installed file after closing.".to_owned());
    Ok(Replacement {
        target: target.to_string_lossy().into_owned(),
        backup: backup_path.to_string_lossy().into_owned(),
        warning,
    })
}

pub fn install(
    root: &Path,
    expected_target: &str,
    staged: &Path,
    size: u64,
    digest: &str,
) -> Result<Replacement, String> {
    let target = running_target(root)?;
    if target.to_str() != Some(expected_target) {
        return Err("AppImage location changed. Check for updates again.".into());
    }
    replace(&target, staged, owner(root)?, size, digest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(path: &Path, payload: &[u8]) -> Vec<u8> {
        let bytes = [b"\x7fELF\0\0\0\0AI\x02".as_slice(), payload].concat();
        fs::write(path, &bytes).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        bytes
    }

    #[test]
    fn replacement_preserves_old_image_and_rejects_bad_digest() {
        let directory = tempfile::tempdir().unwrap();
        let owner = fs::metadata(directory.path()).unwrap().uid();
        let target = directory.path().join("CertTally.AppImage");
        let staged = directory.path().join("staged.AppImage");
        let old = fixture(&target, b"old");
        let new = fixture(&staged, b"new");
        assert!(replace(&target, &staged, owner, new.len() as u64, &"0".repeat(64)).is_err());
        assert_eq!(fs::read(&target).unwrap(), old);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
        let result = replace(
            &target,
            &staged,
            owner,
            new.len() as u64,
            &hex::encode(Sha256::digest(&new)),
        )
        .unwrap();
        assert_eq!(fs::read(&target).unwrap(), new);
        assert_eq!(fs::read(result.backup).unwrap(), old);
        assert_eq!(fs::read(&staged).unwrap(), new);
        assert_eq!(fs::metadata(target).unwrap().mode() & 0o777, 0o700);
    }

    #[test]
    fn links_and_unsafe_permissions_are_rejected() {
        let directory = tempfile::tempdir().unwrap();
        let owner = fs::metadata(directory.path()).unwrap().uid();
        let target = directory.path().join("CertTally.AppImage");
        fixture(&target, b"old");
        let link = directory.path().join("link.AppImage");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(validate_target(&link, owner).is_err());
        fs::hard_link(&target, directory.path().join("hard.AppImage")).unwrap();
        assert!(validate_target(&target, owner).is_err());
        fs::remove_file(directory.path().join("hard.AppImage")).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o722)).unwrap();
        assert!(validate_target(&target, owner).is_err());
    }
}
