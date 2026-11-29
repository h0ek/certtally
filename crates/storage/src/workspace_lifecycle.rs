use crate::{Workspace, DEFAULT_WORKSPACE_ID};
use std::fs::{self, File, Metadata, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub(crate) const INSTANCE_LOCK: &str = ".app-instance.lock";

const DELETING: &str = ".deleting-";

fn canonical_id(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|value| value.to_string() == id)
}

pub(crate) fn plain(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !metadata.file_type().is_symlink()
}

#[cfg(unix)]
fn same_device(base: &Metadata, entry: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    base.dev() == entry.dev()
}

#[cfg(not(unix))]
fn same_device(_: &Metadata, _: &Metadata) -> bool {
    true
}

fn safe_dir(path: &Path) -> Result<Metadata, String> {
    let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !plain(&metadata) || !metadata.is_dir() {
        return Err("Expected a real directory, not a link or reparse point.".into());
    }
    Ok(metadata)
}

fn safe_file(metadata: &Metadata, base: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 {
            return false;
        }
    }
    plain(metadata) && metadata.is_file() && same_device(base, metadata)
}

fn checked_tree(directory: &Path, parent: &Metadata) -> Result<(), String> {
    let base = safe_dir(directory)?;
    if !same_device(parent, &base) {
        return Err("Workspace is on a different filesystem; removal refused.".into());
    }
    for entry in fs::read_dir(directory).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let metadata = fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?;
        let name = entry.file_name();
        match name.to_str() {
            Some("evidence") if plain(&metadata) && metadata.is_dir() && same_device(&base, &metadata) => {
                for item in fs::read_dir(entry.path()).map_err(|e| e.to_string())? {
                    let item = item.map_err(|e| e.to_string())?;
                    let file = fs::symlink_metadata(item.path()).map_err(|e| e.to_string())?;
                    if !safe_file(&file, &base) {
                        return Err("Unexpected evidence directory, link or special file; removal refused.".into());
                    }
                }
            }
            Some("certtally.db" | "certtally.db-wal" | "certtally.db-shm" | "certtally.db-journal" | ".archived" | ".demo-profile") if safe_file(&metadata, &base) => {}
            _ => return Err("Unexpected workspace contents; removal refused. Review the profile directory manually.".into()),
        }
    }
    Ok(())
}

pub fn acquire_instance_lock(root: &Path) -> Result<File, String> {
    crate::create_private_dir(root).map_err(|e| e.to_string())?;
    safe_dir(root)?;
    let path = root.join(INSTANCE_LOCK);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if !plain(&metadata) || !metadata.is_file() => {
            return Err("Invalid application lock file.".into())
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.to_string()),
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&path).map_err(|e| e.to_string())?;
    let metadata = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
    if !plain(&metadata) || !metadata.is_file() {
        return Err("Invalid application lock file.".into());
    }
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(
            "CertTally is already open for this data directory. Close the other instance first."
                .into(),
        ),
        Err(TryLockError::Error(error)) => Err(format!("Cannot lock CertTally data: {error}")),
    }
}

fn archived_workspace(root: &Path, id: &str, confirmation: &str) -> Result<Workspace, String> {
    if !canonical_id(id) || id == DEFAULT_WORKSPACE_ID {
        return Err("The default workspace and invalid workspace IDs cannot be removed.".into());
    }
    let parent = root.join("workspaces");
    let parent_metadata = safe_dir(&parent)?;
    checked_tree(&parent.join(id), &parent_metadata)?;
    let workspace = Workspace::open_existing(root, id).map_err(|e| e.to_string())?;
    if !workspace.is_archived().map_err(|e| e.to_string())? {
        return Err("Archive the workspace before deleting it.".into());
    }
    if workspace.name().map_err(|e| e.to_string())? != confirmation {
        return Err("The confirmation must exactly match the current workspace name.".into());
    }
    Ok(workspace)
}

pub fn backup_archived(
    root: &Path,
    id: &str,
    name: &str,
    destination: &Path,
) -> Result<(), String> {
    let workspace = archived_workspace(root, id, name)?;
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or("Choose an absolute backup path.")?;
    let canonical_parent = parent.canonicalize().map_err(|e| e.to_string())?;
    let managed = root
        .join("workspaces")
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !destination.is_absolute() || canonical_parent.starts_with(&managed) {
        return Err("Save the backup outside the managed workspace directory.".into());
    }
    workspace.create_backup(destination)
}

fn remove_flat_files(directory: &Path, parent: &Metadata) -> Result<(), String> {
    let base = safe_dir(directory)?;
    if !same_device(parent, &base) {
        return Err("Detached directory is on a different filesystem.".into());
    }
    for entry in fs::read_dir(directory).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let metadata = fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?;
        if !safe_file(&metadata, &base) {
            return Err("Unexpected detached file; removal stopped.".into());
        }
        fs::remove_file(entry.path()).map_err(|e| e.to_string())?;
    }
    fs::remove_dir(directory).map_err(|e| e.to_string())
}

fn purge_detached(staged: &Path, detached: &Path, parent: &Metadata) -> Result<(), String> {
    safe_dir(staged)?;
    checked_tree(detached, parent)?;
    let evidence = staged.join("evidence");
    fs::rename(detached.join("evidence"), &evidence).map_err(|e| e.to_string())?;
    checked_tree(detached, parent)?;
    remove_flat_files(&evidence, parent)?;
    remove_flat_files(detached, parent)?;
    fs::remove_dir(staged).map_err(|e| e.to_string())
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovalResult {
    pub remaining_path: Option<String>,
    pub warning: Option<String>,
}

pub fn remove_archived(root: &Path, id: &str, confirmation: &str) -> Result<RemovalResult, String> {
    let workspace = archived_workspace(root, id, confirmation)?;
    let parent = root.join("workspaces");
    let source = parent.join(id);
    workspace
        .connection
        .close()
        .map_err(|(_, e)| e.to_string())?;
    let parent_metadata = safe_dir(&parent)?;
    checked_tree(&source, &parent_metadata)?;
    let staged = parent.join(format!("{DELETING}{id}"));
    #[cfg(unix)]
    let reservation = {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&staged)
    };
    #[cfg(not(unix))]
    let reservation = fs::create_dir(&staged);
    reservation.map_err(|e| format!("Cannot reserve removal directory: {e}"))?;
    let detached = staged.join("workspace");
    if let Err(error) = fs::rename(&source, &detached) {
        let _ = fs::remove_dir(&staged);
        return Err(format!("Workspace was not detached: {error}"));
    }
    let result = purge_detached(&staged, &detached, &parent_metadata);
    match result {
        Ok(()) => Ok(RemovalResult {
            remaining_path: None,
            warning: None,
        }),
        Err(error) => Ok(RemovalResult {
            remaining_path: Some(staged.to_string_lossy().into_owned()),
            warning: Some(error),
        }),
    }
}

pub fn removal_residues(root: &Path) -> Result<Vec<PathBuf>, String> {
    let parent = root.join("workspaces");
    safe_dir(&parent)?;
    let mut paths = Vec::new();
    for entry in fs::read_dir(&parent).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry
            .file_name()
            .to_str()
            .and_then(|name| name.strip_prefix(DELETING))
            .is_some_and(canonical_id)
        {
            paths.push(entry.path());
        }
    }
    paths.sort();
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_is_released_when_handle_closes() {
        let root = tempfile::tempdir().unwrap();
        let first = acquire_instance_lock(root.path()).unwrap();
        assert!(acquire_instance_lock(root.path()).is_err());
        drop(first);
        assert!(acquire_instance_lock(root.path()).is_ok());
    }

    #[test]
    fn removes_only_archived_confirmed_profile_and_preserves_backup() {
        let root = tempfile::tempdir().unwrap();
        let personal = Workspace::open_default(root.path()).unwrap();
        personal.create_category("Retain").unwrap();
        let other = Workspace::create(root.path(), "Other").unwrap();
        let target = Workspace::create(root.path(), "Remove me").unwrap();
        assert!(remove_archived(root.path(), DEFAULT_WORKSPACE_ID, "Personal").is_err());
        assert!(remove_archived(root.path(), "../elsewhere", "Remove me").is_err());
        assert!(remove_archived(root.path(), &target.id, "Remove me").is_err());
        let workspace = Workspace::open_existing(root.path(), &target.id).unwrap();
        workspace.create_category("Archived").unwrap();
        workspace.set_archived(true).unwrap();
        drop(workspace);
        assert!(remove_archived(root.path(), &target.id, "wrong").is_err());
        let directory = root.path().join("workspaces").join(&target.id);
        assert!(backup_archived(
            root.path(),
            &target.id,
            "Remove me",
            &directory.join("backup.zip")
        )
        .is_err());
        let archive = root.path().join("external.zip");
        backup_archived(root.path(), &target.id, "Remove me", &archive).unwrap();
        fs::write(directory.join("evidence/unlinked.txt"), b"orphan").unwrap();
        let result = remove_archived(root.path(), &target.id, "Remove me").unwrap();
        assert!(result.remaining_path.is_none());
        assert!(!directory.exists());
        assert!(removal_residues(root.path()).unwrap().is_empty());
        assert!(Workspace::open_existing(root.path(), &other.id).is_ok());
        assert_eq!(personal.categories().unwrap().len(), 1);
        let restored = Workspace::restore_backup(root.path(), &archive).unwrap();
        assert_eq!(
            Workspace::open_existing(root.path(), &restored.id)
                .unwrap()
                .categories()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn refuses_unexpected_contents_and_lists_interrupted_removal() {
        let root = tempfile::tempdir().unwrap();
        let target = Workspace::create(root.path(), "Test").unwrap();
        let workspace = Workspace::open_existing(root.path(), &target.id).unwrap();
        workspace.set_archived(true).unwrap();
        drop(workspace);
        let parent = root.path().join("workspaces");
        let directory = parent.join(&target.id);
        fs::create_dir(directory.join("evidence/unexpected")).unwrap();
        assert!(remove_archived(root.path(), &target.id, "Test").is_err());
        assert!(directory.join("certtally.db").exists());
        let staged = parent.join(format!("{DELETING}{}", target.id));
        fs::create_dir(&staged).unwrap();
        assert_eq!(removal_residues(root.path()).unwrap(), vec![staged]);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_links_and_preserves_external_files() {
        let root = tempfile::tempdir().unwrap();
        let external = tempfile::tempdir().unwrap();
        let target = Workspace::create(root.path(), "Test").unwrap();
        let workspace = Workspace::open_existing(root.path(), &target.id).unwrap();
        workspace.set_archived(true).unwrap();
        drop(workspace);
        let file = external.path().join("outside.txt");
        fs::write(&file, b"keep").unwrap();
        let directory = root.path().join("workspaces").join(&target.id);
        std::os::unix::fs::symlink(&file, directory.join("evidence/link")).unwrap();
        assert!(remove_archived(root.path(), &target.id, "Test").is_err());
        assert_eq!(fs::read(&file).unwrap(), b"keep");
        fs::remove_file(directory.join("evidence/link")).unwrap();
        fs::hard_link(&file, directory.join("evidence/hardlink")).unwrap();
        assert!(remove_archived(root.path(), &target.id, "Test").is_err());
        assert_eq!(fs::read(&file).unwrap(), b"keep");
        std::os::unix::fs::symlink(&file, root.path().join(".app-instance.lock")).unwrap();
        assert!(acquire_instance_lock(root.path()).is_err());
    }
}
