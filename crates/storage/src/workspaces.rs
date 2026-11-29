use super::DEFAULT_WORKSPACE_ID;
use super::{configure, create_private_dir, StorageError, Workspace};
use rusqlite::{Connection, OpenFlags};
use std::fs;
use std::path::Path;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceSummary {
    pub id: String,
    pub name: String,
}

#[derive(Debug, serde::Serialize)]
pub struct WorkspaceProfile {
    pub id: String,
    pub name: String,
    pub archived: bool,
    pub demo: bool,
    pub error: Option<String>,
}

fn valid_id(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|parsed| parsed.to_string() == id)
}

fn checked_name(name: &str) -> Result<&str, StorageError> {
    let name = name.trim();
    if !(1..=120).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(StorageError::InvalidName);
    }
    Ok(name)
}

pub(super) fn directory_is_real(path: &Path) -> Result<(), StorageError> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || !crate::workspace_lifecycle::plain(&metadata) {
        return Err(StorageError::InvalidDatabase);
    }
    Ok(())
}

pub(super) fn create_workspace(root: &Path, id: &str, name: &str) -> Result<(), StorageError> {
    let parent = root.join("workspaces");
    create_private_dir(&parent)?;
    directory_is_real(&parent)?;
    let destination = parent.join(id);
    if destination.try_exists()? {
        return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists).into());
    }
    let staging = tempfile::Builder::new()
        .prefix(".create-")
        .tempdir_in(&parent)?;
    initialize_workspace(staging.path(), id, name)?;
    fs::rename(staging.path(), destination)?;
    #[cfg(unix)]
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}

fn initialize_workspace(directory: &Path, id: &str, name: &str) -> Result<(), StorageError> {
    create_private_dir(&directory.join("evidence"))?;
    let mut connection = Connection::open(directory.join("certtally.db"))?;
    configure(&mut connection, id, name)
}

impl Workspace {
    pub fn create(root: &Path, name: &str) -> Result<WorkspaceSummary, StorageError> {
        let name = checked_name(name)?;
        let id = Uuid::new_v4().to_string();
        create_workspace(root, &id, name)?;
        Ok(WorkspaceSummary {
            id,
            name: name.to_owned(),
        })
    }

    pub fn open_existing(root: &Path, id: &str) -> Result<Self, StorageError> {
        if !valid_id(id) {
            return Err(StorageError::InvalidDatabase);
        }
        let parent = root.join("workspaces");
        directory_is_real(&parent)?;
        let directory = parent.join(id);
        directory_is_real(&directory)?;
        let database = directory.join("certtally.db");
        let metadata = fs::symlink_metadata(&database)?;
        if !metadata.is_file() || !crate::workspace_lifecycle::plain(&metadata) {
            return Err(StorageError::InvalidDatabase);
        }
        let evidence = directory.join("evidence");
        match fs::symlink_metadata(&evidence) {
            Ok(metadata) if !metadata.is_dir() || !crate::workspace_lifecycle::plain(&metadata) => {
                return Err(StorageError::InvalidDatabase)
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let mut connection =
            Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let application_id: i64 =
            connection.pragma_query_value(None, "application_id", |row| row.get(0))?;
        if application_id != super::APPLICATION_ID {
            return Err(StorageError::InvalidDatabase);
        }
        configure(&mut connection, id, "")?;
        crate::records::register_text_fold(&connection)?;
        create_private_dir(&evidence)?;
        Ok(Self {
            directory,
            connection,
        })
    }

    pub fn profiles(root: &Path) -> Result<Vec<WorkspaceProfile>, StorageError> {
        let parent = root.join("workspaces");
        create_private_dir(&parent)?;
        directory_is_real(&parent)?;
        let mut ids = vec![DEFAULT_WORKSPACE_ID.to_owned()];
        for entry in fs::read_dir(&parent)? {
            let id = entry?.file_name().to_string_lossy().into_owned();
            if valid_id(&id) && id != DEFAULT_WORKSPACE_ID {
                ids.push(id);
            }
        }
        let mut profiles = Vec::with_capacity(ids.len());
        for id in ids {
            let opened = if id == DEFAULT_WORKSPACE_ID {
                Self::open_default(root)
            } else {
                Self::open_existing(root, &id)
            };
            let details = opened.and_then(|w| Ok((w.name()?, w.is_archived()?, w.is_demo()?)));
            let (name, archived, demo, error) = match details {
                Ok((name, archived, demo)) => (name, archived, demo, None),
                Err(e) => (id.clone(), false, false, Some(e.to_string())),
            };
            profiles.push(WorkspaceProfile {
                id,
                name,
                archived,
                demo,
                error,
            });
        }
        profiles.sort_by_cached_key(|p| (p.name.to_lowercase(), p.id.clone()));
        Ok(profiles)
    }

    pub fn list(root: &Path) -> Result<Vec<WorkspaceSummary>, StorageError> {
        Ok(Self::profiles(root)?
            .into_iter()
            .filter(|p| p.error.is_none())
            .map(|p| WorkspaceSummary {
                id: p.id,
                name: p.name,
            })
            .collect())
    }

    pub fn rename(&self, name: &str) -> Result<(), StorageError> {
        self.connection.execute(
            "UPDATE workspace_metadata SET display_name=?1 WHERE id=1",
            [checked_name(name)?],
        )?;
        Ok(())
    }
}

impl Workspace {
    pub fn is_archived(&self) -> Result<bool, StorageError> {
        marker_exists(&self.directory.join(".archived"))
    }

    pub fn is_demo(&self) -> Result<bool, StorageError> {
        marker_exists(&self.directory.join(".demo-profile"))
    }

    pub(crate) fn mark_demo(&self) -> Result<(), StorageError> {
        create_marker(&self.directory.join(".demo-profile"))
    }

    pub fn set_archived(&self, archived: bool) -> Result<(), StorageError> {
        let id: String = self.connection.query_row(
            "SELECT workspace_id FROM workspace_metadata WHERE id=1",
            [],
            |row| row.get(0),
        )?;
        if id == super::DEFAULT_WORKSPACE_ID {
            return Err(StorageError::InvalidDatabase);
        }
        let marker = self.directory.join(".archived");
        if archived {
            create_marker(&marker)
        } else {
            if marker_exists(&marker)? {
                fs::remove_file(marker)?;
            }
            Ok(())
        }
    }
}

fn marker_exists(path: &Path) -> Result<bool, StorageError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() && metadata.len() == 0 => Ok(true),
        Ok(_) => Err(StorageError::InvalidDatabase),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn create_marker(path: &Path) -> Result<(), StorageError> {
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(file) => {
            file.sync_all()?;
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            if marker_exists(path)? {
                Ok(())
            } else {
                Err(StorageError::InvalidDatabase)
            }
        }
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simultaneous_default_open_publishes_one_complete_profile() {
        let root = tempfile::tempdir().unwrap();
        let barrier = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    barrier.wait();
                    assert_eq!(
                        Workspace::open_default(root.path())
                            .unwrap()
                            .name()
                            .unwrap(),
                        "Personal"
                    );
                });
            }
        });
        assert_eq!(Workspace::list(root.path()).unwrap().len(), 1);
    }

    #[test]
    fn creates_lists_renames_and_isolates_workspaces() {
        let root = tempfile::tempdir().unwrap();
        let created = Workspace::create(root.path(), " Work ").unwrap();
        let work = Workspace::open_existing(root.path(), &created.id).unwrap();
        work.connection
            .execute("INSERT INTO categories(name) VALUES ('Work only')", [])
            .unwrap();
        work.rename("Professional").unwrap();
        let personal = Workspace::open_default(root.path()).unwrap();
        let count: i64 = personal
            .connection
            .query_row("SELECT count(*) FROM categories", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
        assert_ne!(personal.directory, work.directory);
        assert!(work.directory.join("evidence").is_dir());
        let list = Workspace::list(root.path()).unwrap();
        assert_eq!(list.len(), 2);
        assert!(list
            .iter()
            .any(|entry| entry.id == created.id && entry.name == "Professional"));
    }

    #[test]
    fn incomplete_profiles_are_reported_without_hiding_healthy_ones() {
        let root = tempfile::tempdir().unwrap();
        let healthy = Workspace::create(root.path(), "Work").unwrap();
        let broken = root.path().join("workspaces").join(DEFAULT_WORKSPACE_ID);
        fs::create_dir(&broken).unwrap();
        fs::write(broken.join("retained"), b"original").unwrap();
        let profiles = Workspace::profiles(root.path()).unwrap();
        assert!(profiles
            .iter()
            .any(|p| p.id == DEFAULT_WORKSPACE_ID && p.error.is_some()));
        assert_eq!(Workspace::list(root.path()).unwrap(), [healthy]);
        assert_eq!(fs::read(broken.join("retained")).unwrap(), b"original");
        assert!(!broken.join("certtally.db").exists());
    }

    #[test]
    fn rejects_traversal_missing_and_invalid_names() {
        let root = tempfile::tempdir().unwrap();
        assert!(Workspace::create(root.path(), " ").is_err());
        assert!(Workspace::open_existing(root.path(), "../outside").is_err());
        let id = Uuid::new_v4().to_string();
        assert!(Workspace::open_existing(root.path(), &id).is_err());
        assert!(!root.path().join("workspaces").join(id).exists());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_workspace() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let parent = root.path().join("workspaces");
        fs::create_dir(&parent).unwrap();
        let id = Uuid::new_v4().to_string();
        std::os::unix::fs::symlink(other.path(), parent.join(&id)).unwrap();
        assert!(Workspace::open_existing(root.path(), &id).is_err());
        std::os::unix::fs::symlink(other.path(), parent.join(DEFAULT_WORKSPACE_ID)).unwrap();
        assert!(Workspace::open_default(root.path()).is_err());
    }
}

#[cfg(test)]
mod archive_tests {
    use super::*;

    #[test]
    fn archive_is_reversible_and_never_removes_data() {
        let root = tempfile::tempdir().unwrap();
        let personal = Workspace::open_default(root.path()).unwrap();
        assert!(personal.set_archived(true).is_err());
        let entry = Workspace::create(root.path(), "Example").unwrap();
        let workspace = Workspace::open_existing(root.path(), &entry.id).unwrap();
        workspace.create_category("Retained").unwrap();
        workspace.set_archived(true).unwrap();
        workspace.set_archived(true).unwrap();
        drop(workspace);
        let workspace = Workspace::open_existing(root.path(), &entry.id).unwrap();
        assert!(workspace.is_archived().unwrap());
        assert!(!workspace.is_demo().unwrap());
        assert_eq!(workspace.categories().unwrap().len(), 1);
        workspace.set_archived(false).unwrap();
        workspace.set_archived(false).unwrap();
        assert!(!workspace.is_archived().unwrap());
    }

    #[test]
    fn demo_marker_does_not_depend_on_display_name() {
        let root = tempfile::tempdir().unwrap();
        let entry = Workspace::create(root.path(), "Demo (fictional)").unwrap();
        let workspace = Workspace::open_existing(root.path(), &entry.id).unwrap();
        assert!(!workspace.is_demo().unwrap());
        workspace.mark_demo().unwrap();
        workspace.rename("Renamed").unwrap();
        assert!(workspace.is_demo().unwrap());
    }
}
