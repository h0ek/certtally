use crate::{create_private_dir, workspace_lifecycle};
use rusqlite::{Connection, OpenFlags};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

pub(crate) const LEGACY_DIRECTORY: &str = "space.outer.certtally";
const DATA_DIRECTORY: &str = "certtally";
const MIGRATION_MARKER: &str = ".legacy-data-migrated";
const MARKER_CONTENT: &[u8] = b"1\n";
const MANAGED_DIRECTORIES: [&str; 4] = [
    "workspaces",
    "templates",
    "catalogue-trust",
    "release-trust",
];

pub struct AppDataPaths {
    current: PathBuf,
    legacy: PathBuf,
}

#[derive(Debug)]
pub struct DataLocks {
    _current: File,
    _legacy: Option<File>,
}

impl AppDataPaths {
    pub fn resolve() -> Result<Self, String> {
        let base = dirs::data_dir()
            .filter(|path| path.is_absolute())
            .ok_or("The system's user data directory is unavailable.")?;
        Ok(Self::under(&base))
    }

    fn under(base: &Path) -> Self {
        Self {
            current: base.join(DATA_DIRECTORY),
            legacy: base.join(LEGACY_DIRECTORY),
        }
    }

    pub fn current(&self) -> &Path {
        &self.current
    }

    pub fn prepare(&self) -> Result<DataLocks, String> {
        self.prepare_inner().map_err(|error| {
            format!(
                "Could not open CertTally data at {}. Previous location: {}.\n\n{error}",
                self.current.display(),
                self.legacy.display()
            )
        })
    }

    fn prepare_inner(&self) -> Result<DataLocks, String> {
        let legacy_exists = directory_exists(&self.legacy).map_err(|e| e.to_string())?;
        let legacy_lock = if legacy_exists
            && (fs::symlink_metadata(self.legacy.join(workspace_lifecycle::INSTANCE_LOCK))
                .map(|_| true)
                .or_else(ignore_missing)
                .map_err(|e| e.to_string())?
                || !self.managed_directories()?.is_empty())
        {
            Some(workspace_lifecycle::acquire_instance_lock(&self.legacy)?)
        } else {
            None
        };

        let current_exists = directory_exists(&self.current).map_err(|e| e.to_string())?;
        if legacy_lock.is_some() {
            let managed = self.managed_directories()?;
            if !managed.is_empty() {
                if current_exists {
                    if !migration_complete(&self.current).map_err(|e| e.to_string())? {
                        return Err("Both locations contain or reserve application data. Close CertTally and move the unused data to a safe location before retrying. Nothing was merged.".into());
                    }
                } else {
                    self.migrate(&managed).map_err(|e| e.to_string())?;
                }
            }
        }

        Ok(DataLocks {
            _current: workspace_lifecycle::acquire_instance_lock(&self.current)?,
            _legacy: legacy_lock,
        })
    }

    fn managed_directories(&self) -> Result<Vec<&'static str>, String> {
        let mut managed = Vec::new();
        for name in MANAGED_DIRECTORIES {
            if directory_exists(&self.legacy.join(name)).map_err(|e| e.to_string())? {
                managed.push(name);
            }
        }
        Ok(managed)
    }

    fn migrate(&self, managed: &[&str]) -> io::Result<()> {
        let parent = self
            .current
            .parent()
            .ok_or_else(|| io::Error::other("The current data directory has no parent."))?;
        let staging = tempfile::Builder::new()
            .prefix(".certtally-migration-")
            .tempdir_in(parent)?;

        let mut databases = Vec::new();
        for name in managed {
            copy_directory(
                &self.legacy.join(name),
                &staging.path().join(name),
                &mut databases,
            )?;
        }
        for database in databases {
            check_database(&database)?;
            if let Some(parent) = database.parent() {
                sync_directory(parent)?;
            }
        }
        write_private(&staging.path().join(MIGRATION_MARKER), MARKER_CONTENT)?;
        sync_directory(staging.path())?;
        publish(staging.path(), &self.current)?;
        sync_directory(parent)
    }
}

fn ignore_missing(error: io::Error) -> io::Result<bool> {
    if error.kind() == ErrorKind::NotFound {
        Ok(false)
    } else {
        Err(error)
    }
}

fn directory_exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && workspace_lifecycle::plain(&metadata) => Ok(true),
        Ok(_) => Err(io::Error::other(format!(
            "Expected a directory without a symbolic link or reparse point at {}.",
            path.display()
        ))),
        Err(error) => ignore_missing(error),
    }
}

fn migration_complete(root: &Path) -> io::Result<bool> {
    let marker = root.join(MIGRATION_MARKER);
    match open_source_file(&marker) {
        Ok(file) => {
            let mut contents = Vec::new();
            file.take((MARKER_CONTENT.len() + 1) as u64)
                .read_to_end(&mut contents)?;
            Ok(contents == MARKER_CONTENT)
        }
        Err(error) => ignore_missing(error),
    }
}

fn copy_directory(
    source: &Path,
    destination: &Path,
    databases: &mut Vec<PathBuf>,
) -> io::Result<()> {
    if !directory_exists(source)? {
        return Err(io::Error::other(format!(
            "Data directory disappeared: {}.",
            source.display()
        )));
    }
    create_private_dir(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        let metadata = fs::symlink_metadata(entry.path())?;
        if !workspace_lifecycle::plain(&metadata) {
            return Err(io::Error::other(format!(
                "Refusing to copy a symbolic link or reparse point at {}.",
                entry.path().display()
            )));
        }
        if source
            .file_name()
            .is_some_and(|part| part == "release-trust")
            && name == "downloads"
            && metadata.is_dir()
        {
            continue;
        }
        let sqlite_directory = !source.file_name().is_some_and(|part| part == "evidence");
        if sqlite_directory
            && metadata.is_file()
            && matches!(
                name.to_str(),
                Some("certtally.db-shm" | "catalog.db-shm" | "state.db-shm")
            )
        {
            continue;
        }
        let target = destination.join(&name);
        if metadata.is_dir() {
            copy_directory(&entry.path(), &target, databases)?;
        } else if metadata.is_file() {
            let mut input = open_source_file(&entry.path())?;
            let mut output = private_file(&target)?;
            let copied = io::copy(&mut input, &mut output)?;
            let after = input.metadata()?;
            if copied != metadata.len()
                || after.len() != metadata.len()
                || after.modified()? != metadata.modified()?
            {
                return Err(io::Error::other(format!(
                    "Data file changed: {}.",
                    entry.path().display()
                )));
            }
            output.sync_all()?;
            if matches!(
                name.to_str(),
                Some("certtally.db" | "catalog.db" | "state.db")
            ) && sqlite_directory
            {
                databases.push(target);
            }
        } else {
            return Err(io::Error::other(format!(
                "Refusing to copy a special file at {}.",
                entry.path().display()
            )));
        }
    }
    sync_directory(destination)
}

fn open_source_file(path: &Path) -> io::Result<File> {
    #[cfg(target_os = "linux")]
    let file: File = rustix::fs::open(
        path,
        rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK,
        rustix::fs::Mode::empty(),
    )
    .map_err(io::Error::from)?
    .into();
    #[cfg(not(target_os = "linux"))]
    let file = {
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.custom_flags(0x0020_0000);
        }
        options.open(path)?
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() || !workspace_lifecycle::plain(&metadata) {
        return Err(io::Error::other(format!(
            "Not a regular data file: {}.",
            path.display()
        )));
    }
    Ok(file)
}

fn private_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = private_file(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn check_database(path: &Path) -> io::Result<()> {
    let check = || -> rusqlite::Result<String> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.pragma_update(None, "trusted_schema", false)?;
        db.pragma_query_value(None, "quick_check", |row| row.get(0))
    };
    match check() {
        Ok(answer) if answer == "ok" => Ok(()),
        Ok(answer) => Err(io::Error::other(format!(
            "SQLite check failed at {}: {answer}",
            path.display()
        ))),
        Err(error) => Err(io::Error::other(format!(
            "Could not verify SQLite data at {}: {error}",
            path.display()
        ))),
    }
}

fn sync_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        File::open(path)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn publish(source: &Path, destination: &Path) -> io::Result<()> {
    use rustix::fs::{renameat_with, RenameFlags, CWD};
    renameat_with(CWD, source, CWD, destination, RenameFlags::NOREPLACE).map_err(Into::into)
}

#[cfg(windows)]
fn publish(source: &Path, destination: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};
    let source: Vec<_> = source.as_os_str().encode_wide().chain([0]).collect();
    let destination: Vec<_> = destination.as_os_str().encode_wide().chain([0]).collect();
    if unsafe {
        MoveFileExW(
            source.as_ptr(),
            destination.as_ptr(),
            MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", windows)))]
fn publish(_source: &Path, _destination: &Path) -> io::Result<()> {
    Err(io::Error::new(
        ErrorKind::Unsupported,
        "Automatic data migration is available on Linux and Windows.",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{release_trust, templates::TemplateCatalog, ActivityRecord, Workspace};

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_uses_absolute_xdg_or_the_system_home_default() {
        const EXPECTED: &str = "CERTTALLY_TEST_EXPECTED_DATA";
        if let Some(expected) = std::env::var_os(EXPECTED) {
            let paths = AppDataPaths::resolve().unwrap();
            let base = PathBuf::from(expected);
            assert_eq!(paths.current, base.join("certtally"));
            assert_eq!(paths.legacy, base.join("space.outer.certtally"));
            return;
        }

        let fixture = tempfile::tempdir().unwrap();
        let default = dirs::home_dir().unwrap().join(".local/share");
        for (xdg, expected) in [
            (None, default.as_path()),
            (Some(Path::new("")), default.as_path()),
            (Some(Path::new("relative/path")), default.as_path()),
            (Some(fixture.path()), fixture.path()),
        ] {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child.args([
                "--exact",
                "app_data::tests::linux_uses_absolute_xdg_or_the_system_home_default",
            ]);
            child.env(EXPECTED, expected);
            if let Some(xdg) = xdg {
                child.env("XDG_DATA_HOME", xdg.as_os_str());
            } else {
                child.env_remove("XDG_DATA_HOME");
            }
            let result = child.output().unwrap();
            assert!(
                result.status.success()
                    && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
                "{result:?}"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_uses_the_system_roaming_data_directory() {
        let paths = AppDataPaths::resolve().unwrap();
        assert_eq!(paths.current, dirs::data_dir().unwrap().join("certtally"));
    }

    #[test]
    fn fresh_and_current_only_installations_use_the_new_location() {
        let fixture = tempfile::tempdir().unwrap();
        let paths = AppDataPaths::under(&fixture.path().join("new-base"));
        let locks = paths.prepare().unwrap();
        assert!(!paths.legacy.exists());
        assert!(paths.prepare().is_err());
        let workspace = Workspace::open_default(paths.current()).unwrap();
        workspace
            .create_category("Retained through restart")
            .unwrap();
        drop(workspace);
        drop(locks);

        let _locks = paths.prepare().unwrap();
        assert_eq!(
            Workspace::open_default(paths.current())
                .unwrap()
                .categories()
                .unwrap()[0]
                .name,
            "Retained through restart"
        );
        assert!(!paths.current.join(MIGRATION_MARKER).exists());
        assert!(!paths.legacy.exists());
    }

    #[test]
    fn webview_only_legacy_directory_does_not_conflict() {
        let fixture = tempfile::tempdir().unwrap();
        let paths = AppDataPaths::under(fixture.path());
        create_private_dir(&paths.legacy.join("webkitgtk")).unwrap();
        fs::write(paths.legacy.join("webkitgtk/preferences"), b"fixture").unwrap();
        for _ in 0..2 {
            let _locks = paths.prepare().unwrap();
            assert!(!paths.current.join("webkitgtk").exists());
            assert!(!paths
                .legacy
                .join(workspace_lifecycle::INSTANCE_LOCK)
                .exists());
            assert_eq!(
                fs::read(paths.legacy.join("webkitgtk/preferences")).unwrap(),
                b"fixture"
            );
        }
    }

    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn migration_preserves_workspaces_wal_evidence_catalogue_and_backups() {
        let fixture = tempfile::tempdir().unwrap();
        let paths = AppDataPaths::under(fixture.path());
        let old = Workspace::open_default(&paths.legacy).unwrap();
        let activity = old
            .create_activity_checked(ActivityRecord {
                title: "Migrated activity".into(),
                kind: "course".into(),
                status: "unknown".into(),
                ..ActivityRecord::default()
            })
            .unwrap();
        let attachment = fixture.path().join("proof.txt");
        fs::write(&attachment, b"synthetic attachment").unwrap();
        let evidence = old
            .attach_evidence("activity", &activity.id, &attachment)
            .unwrap();
        let original_wal = old.database_path().with_file_name("certtally.db-wal");
        let wal = fs::read(original_wal.clone()).unwrap();
        assert!(!wal.is_empty());
        let secondary = Workspace::create(&paths.legacy, "Archived profile").unwrap();
        Workspace::open_existing(&paths.legacy, &secondary.id)
            .unwrap()
            .set_archived(true)
            .unwrap();

        let mut catalogue = TemplateCatalog::open(&paths.legacy).unwrap();
        catalogue
            .import_json(include_bytes!(
                "../../../templates/examples/example-pack.json"
            ))
            .unwrap();
        let templates = catalogue.list_latest().unwrap();
        assert!(!templates.is_empty());
        let fingerprint = "a".repeat(64);
        release_trust::observe_release(&paths.legacy, (4, 2, 1), Some(&fingerprint)).unwrap();
        create_private_dir(&paths.legacy.join("release-trust/downloads")).unwrap();
        fs::write(
            paths.legacy.join("release-trust/downloads/partial"),
            b"fixture",
        )
        .unwrap();
        create_private_dir(&paths.legacy.join("logs")).unwrap();

        let old_instance = workspace_lifecycle::acquire_instance_lock(&paths.legacy).unwrap();
        assert!(paths.prepare().unwrap_err().contains("already open"));
        assert!(!paths.current.exists());
        drop(old_instance);
        let locks = paths.prepare().unwrap();
        assert!(workspace_lifecycle::acquire_instance_lock(&paths.legacy).is_err());
        assert_eq!(fs::read(original_wal).unwrap(), wal);
        assert!(!paths.current.join("release-trust/downloads").exists());
        assert!(!paths.current.join("logs").exists());
        assert_eq!(
            TemplateCatalog::open(paths.current())
                .unwrap()
                .list_latest()
                .unwrap(),
            templates
        );
        assert!(release_trust::observe_release(paths.current(), (4, 2, 0), None).is_err());

        let workspace = Workspace::open_default(paths.current()).unwrap();
        assert_eq!(workspace.activities().unwrap()[0].id, activity.id);
        assert!(Workspace::open_existing(paths.current(), &secondary.id)
            .unwrap()
            .is_archived()
            .unwrap());
        assert_eq!(
            workspace.verified_evidence(&evidence.id).unwrap().2,
            b"synthetic attachment"
        );
        let backup = fixture.path().join("migrated.zip");
        workspace.create_backup(&backup).unwrap();
        let restored = Workspace::restore_backup(paths.current(), &backup).unwrap();
        let restored = Workspace::open_existing(paths.current(), &restored.id).unwrap();
        assert_eq!(
            restored.verified_evidence(&evidence.id).unwrap().2,
            b"synthetic attachment"
        );
        drop(workspace);
        drop(locks);

        let _locks = paths.prepare().unwrap();
        assert_eq!(
            Workspace::open_default(paths.current())
                .unwrap()
                .activities()
                .unwrap()
                .len(),
            1
        );
        assert!(paths
            .legacy
            .join("release-trust/downloads/partial")
            .is_file());
        assert!(paths.legacy.join("logs").is_dir());
    }

    #[test]
    fn independent_locations_conflict_even_when_the_new_directory_is_empty() {
        let fixture = tempfile::tempdir().unwrap();
        let paths = AppDataPaths::under(fixture.path());
        let old = Workspace::open_default(&paths.legacy).unwrap();
        old.create_category("Old profile").unwrap();
        drop(old);
        create_private_dir(paths.current()).unwrap();
        assert!(paths.prepare().unwrap_err().contains("Both locations"));
        assert_eq!(fs::read_dir(paths.current()).unwrap().count(), 0);
        let current = Workspace::open_default(paths.current()).unwrap();
        current.create_category("New profile").unwrap();
        drop(current);
        assert!(paths.prepare().unwrap_err().contains("Both locations"));
        for (root, name) in [
            (&paths.legacy, "Old profile"),
            (&paths.current, "New profile"),
        ] {
            let workspace = Workspace::open_default(root).unwrap();
            let categories = workspace.categories().unwrap();
            assert_eq!(categories.len(), 1);
            assert_eq!(categories[0].name, name);
        }
    }

    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn damaged_legacy_database_is_retained_and_migration_can_be_retried() {
        let fixture = tempfile::tempdir().unwrap();
        let paths = AppDataPaths::under(fixture.path());
        let database = Workspace::open_default(&paths.legacy)
            .unwrap()
            .database_path();
        let valid = fs::read(&database).unwrap();
        fs::write(&database, b"damaged SQLite file").unwrap();
        assert!(paths.prepare().unwrap_err().contains("SQLite"));
        assert!(!paths.current.exists());
        assert_eq!(fs::read(&database).unwrap(), b"damaged SQLite file");
        assert!(!fs::read_dir(fixture.path()).unwrap().any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".certtally-migration-")
        }));
        fs::write(database, valid).unwrap();
        let _locks = paths.prepare().unwrap();
        assert!(Workspace::open_default(paths.current()).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinked_source_destination_and_evidence() {
        use std::os::unix::fs::symlink;
        let fixture = tempfile::tempdir().unwrap();
        let paths = AppDataPaths::under(fixture.path());
        let outside = fixture.path().join("outside");
        create_private_dir(&outside).unwrap();
        symlink(&outside, &paths.current).unwrap();
        assert!(paths.prepare().unwrap_err().contains("symbolic link"));
        fs::remove_file(&paths.current).unwrap();
        symlink(&outside, &paths.legacy).unwrap();
        assert!(paths.prepare().unwrap_err().contains("symbolic link"));
        assert!(fs::read_dir(&outside).unwrap().next().is_none());
        fs::remove_file(&paths.legacy).unwrap();
        let workspace = Workspace::open_default(&paths.legacy).unwrap();
        let link = workspace
            .database_path()
            .with_file_name("evidence")
            .join("linked");
        symlink(&outside, link).unwrap();
        assert!(paths.prepare().unwrap_err().contains("symbolic link"));
        assert!(!paths.current.exists());
    }

    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn atomic_publication_cannot_replace_an_existing_empty_directory() {
        let fixture = tempfile::tempdir().unwrap();
        let source = fixture.path().join("staging");
        let target = fixture.path().join("certtally");
        create_private_dir(&source).unwrap();
        create_private_dir(&target).unwrap();
        write_private(&source.join("fixture"), b"preserve me").unwrap();
        assert!(publish(&source, &target).is_err());
        assert_eq!(fs::read(source.join("fixture")).unwrap(), b"preserve me");
        assert_eq!(fs::read_dir(target).unwrap().count(), 0);
    }
}
