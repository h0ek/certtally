use crate::create_private_dir;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const APPLICATION_ID: i64 = 0x4354_5550;
pub type ReleaseVersion = (u32, u32, u32);

fn valid_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn plain(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !metadata.file_type().is_symlink()
}

fn private_directory(path: &Path) -> Result<(), String> {
    create_private_dir(path).map_err(|_| "Could not create update directory.")?;
    let metadata = fs::symlink_metadata(path).map_err(|_| "Could not inspect update directory.")?;
    if !plain(&metadata) || !metadata.is_dir() {
        return Err("Invalid update directory.".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err("Update directory permissions are not private.".into());
        }
    }
    Ok(())
}

fn checked_file(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if plain(&metadata) && metadata.is_file() => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if metadata.nlink() != 1 {
                    return Err("Unexpected linked update file.".into());
                }
            }
            Ok(true)
        }
        Ok(_) => Err("Invalid update file.".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err("Could not inspect update file.".into()),
    }
}

fn trust_directory(root: &Path) -> Result<PathBuf, String> {
    create_private_dir(root).map_err(|_| "Could not access application data directory.")?;
    let metadata =
        fs::symlink_metadata(root).map_err(|_| "Could not inspect application data directory.")?;
    if !plain(&metadata) || !metadata.is_dir() {
        return Err("Invalid application data directory.".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o022 != 0 {
            return Err("Application data directory is writable by other users.".into());
        }
    }
    let directory = root.join("release-trust");
    private_directory(&directory)?;
    Ok(directory)
}

pub fn observe_release(
    root: &Path,
    version: ReleaseVersion,
    digest: Option<&str>,
) -> Result<(), String> {
    if digest.is_some_and(|value| !valid_digest(value)) {
        return Err("Invalid release manifest digest.".into());
    }
    let directory = trust_directory(root)?;
    let path = directory.join("state.db");
    let exists = checked_file(&path)?;
    for name in ["state.db-journal", "state.db-wal", "state.db-shm"] {
        if checked_file(&directory.join(name))? && !exists {
            return Err("Incomplete release trust database.".into());
        }
    }
    if !exists && digest.is_none() {
        return Ok(());
    }
    let invalid = |_| "Release trust database is unavailable or invalid.".to_owned();
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | if digest.is_some() {
            OpenFlags::SQLITE_OPEN_CREATE
        } else {
            OpenFlags::empty()
        };
    let mut connection = Connection::open_with_flags(&path, flags).map_err(invalid)?;
    connection
        .busy_timeout(Duration::from_secs(5))
        .map_err(invalid)?;
    connection
        .pragma_update(None, "trusted_schema", false)
        .map_err(invalid)?;
    connection
        .pragma_update(None, "synchronous", "FULL")
        .map_err(invalid)?;
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(invalid)?;
    let id: i64 = tx
        .pragma_query_value(None, "application_id", |row| row.get(0))
        .map_err(invalid)?;
    let schema: i64 = tx
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(invalid)?;
    if id == 0 && schema == 0 && !exists && digest.is_some() {
        let count: i64 = tx
            .query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*'",
                [],
                |row| row.get(0),
            )
            .map_err(invalid)?;
        if count != 0 {
            return Err("Unexpected release trust database.".into());
        }
        tx.execute_batch("CREATE TABLE trusted_release (id INTEGER PRIMARY KEY CHECK(id=1), major INTEGER NOT NULL CHECK(major BETWEEN 0 AND 4294967295), minor INTEGER NOT NULL CHECK(minor BETWEEN 0 AND 4294967295), patch INTEGER NOT NULL CHECK(patch BETWEEN 0 AND 4294967295), digest TEXT NOT NULL CHECK(length(digest)=64)) STRICT;").map_err(invalid)?;
        tx.pragma_update(None, "application_id", APPLICATION_ID)
            .map_err(invalid)?;
        tx.pragma_update(None, "user_version", 1).map_err(invalid)?;
    } else if id != APPLICATION_ID || schema != 1 {
        return Err("Unsupported or incomplete release trust database.".into());
    }
    let previous: Option<(u32, u32, u32, String)> = tx
        .query_row(
            "SELECT major,minor,patch,digest FROM trusted_release WHERE id=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(invalid)?;
    if let Some((major, minor, patch, old_digest)) = previous {
        if !valid_digest(&old_digest) {
            return Err("Invalid stored release manifest digest.".into());
        }
        let old_version = (major, minor, patch);
        if version < old_version
            || (version == old_version && digest.is_some_and(|value| value != old_digest))
        {
            return Err("Older or conflicting release manifest rejected. The previously verified release is newer or different.".into());
        }
    } else if id == APPLICATION_ID {
        return Err("Release trust state is missing.".into());
    }
    if let Some(digest) = digest {
        tx.execute("INSERT INTO trusted_release (id,major,minor,patch,digest) VALUES (1,?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET major=excluded.major,minor=excluded.minor,patch=excluded.patch,digest=excluded.digest", params![version.0, version.1, version.2, digest]).map_err(invalid)?;
    }
    tx.commit().map_err(invalid)
}

pub fn download_destination(root: &Path, filename: &str) -> Result<PathBuf, String> {
    if filename.len() > 128
        || !filename.starts_with("certtally-")
        || !filename
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_'))
        || !(filename.ends_with("-linux-x86_64.AppImage")
            || filename.ends_with("-windows-x86_64.exe"))
    {
        return Err("Invalid staged release filename.".into());
    }
    let directory = trust_directory(root)?.join("downloads");
    private_directory(&directory)?;
    let destination = directory.join(filename);
    checked_file(&destination)?;
    Ok(destination)
}

pub fn temporary_download(destination: &Path) -> Result<tempfile::NamedTempFile, String> {
    let directory = destination.parent().ok_or("Invalid update destination.")?;
    private_directory(directory)?;
    tempfile::Builder::new()
        .prefix(".partial-")
        .tempfile_in(directory)
        .map_err(|_| "Could not create temporary update file.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkpoint_is_monotonic_and_rejects_equivocation() {
        let root = tempfile::tempdir().unwrap();
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let observe = |version, digest| observe_release(root.path(), version, digest);
        observe((9, 0, 0), None).unwrap();
        observe((1, 9, 0), Some(&a)).unwrap();
        observe((1, 10, 0), Some(&b)).unwrap();
        assert!(observe((1, 9, 99), Some(&a)).is_err());
        assert!(observe((1, 9, 99), None).is_err());
        assert!(observe((1, 10, 0), Some(&a)).is_err());
        observe((1, 10, 0), Some(&b)).unwrap();
        observe((9, 0, 0), None).unwrap();
        observe((2, 0, 0), Some(&a)).unwrap();
        let db = root.path().join("release-trust/state.db");
        Connection::open(db)
            .unwrap()
            .execute("DELETE FROM trusted_release", [])
            .unwrap();
        assert!(observe((3, 0, 0), Some(&b)).is_err());
    }

    #[test]
    fn staging_is_private_and_never_replaces_existing_file() {
        let root = tempfile::tempdir().unwrap();
        assert!(download_destination(root.path(), "../bad.exe").is_err());
        let path = download_destination(root.path(), "certtally-1.0.0-windows-x86_64.exe").unwrap();
        let first = temporary_download(&path).unwrap();
        fs::write(first.path(), b"first").unwrap();
        first.persist_noclobber(&path).unwrap();
        let next = temporary_download(&path).unwrap();
        assert!(next.persist_noclobber(&path).is_err());
        assert_eq!(fs::read(path).unwrap(), b"first");
    }
}
