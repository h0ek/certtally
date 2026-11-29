use crate::{create_private_dir, workspaces::directory_is_real};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::{fs, path::Path, time::Duration};

const APPLICATION_ID: i64 = 0x4354_4341;

fn valid_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn remember_index(
    root: &Path,
    generation: u32,
    digest: &str,
    baseline_generation: u32,
    baseline_digest: &str,
) -> Result<(), String> {
    if generation == 0
        || baseline_generation == 0
        || !valid_digest(digest)
        || !valid_digest(baseline_digest)
    {
        return Err("Invalid catalogue trust metadata.".into());
    }
    let reject = |g, h: &str| generation < g || (generation == g && digest != h);
    if reject(baseline_generation, baseline_digest) {
        return Err("Catalogue is older than or conflicts with the bundled release.".into());
    }
    let unavailable = |_| "Could not access catalogue trust state.".to_owned();
    create_private_dir(root).map_err(unavailable)?;
    directory_is_real(root).map_err(|_| "Invalid catalogue trust root.".to_owned())?;
    let directory = root.join("catalogue-trust");
    create_private_dir(&directory).map_err(unavailable)?;
    directory_is_real(&directory).map_err(|_| "Invalid catalogue trust directory.".to_owned())?;
    let path = directory.join("state.db");
    for file in [
        path.clone(),
        directory.join("state.db-journal"),
        directory.join("state.db-wal"),
        directory.join("state.db-shm"),
    ] {
        match fs::symlink_metadata(file) {
            Ok(metadata) if !metadata.file_type().is_file() => {
                return Err("Invalid catalogue trust file.".into())
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(unavailable(error)),
        }
    }
    let sql_error = |_| "Catalogue trust database is unavailable or invalid.".to_owned();
    let mut connection = Connection::open(path).map_err(sql_error)?;
    connection
        .busy_timeout(Duration::from_secs(5))
        .map_err(sql_error)?;
    connection
        .pragma_update(None, "trusted_schema", false)
        .map_err(sql_error)?;
    connection
        .pragma_update(None, "synchronous", "FULL")
        .map_err(sql_error)?;
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let id: i64 = tx
        .pragma_query_value(None, "application_id", |row| row.get(0))
        .map_err(sql_error)?;
    let version: i64 = tx
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(sql_error)?;
    if id == 0 && version == 0 {
        let count: i64 = tx
            .query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*'",
                [],
                |row| row.get(0),
            )
            .map_err(sql_error)?;
        if count != 0 {
            return Err("Unexpected catalogue trust database.".into());
        }
        tx.execute_batch("CREATE TABLE trusted_index (id INTEGER PRIMARY KEY CHECK(id=1), generation INTEGER NOT NULL CHECK(generation BETWEEN 1 AND 4294967295), digest TEXT NOT NULL CHECK(length(digest)=64)) STRICT;").map_err(sql_error)?;
        tx.pragma_update(None, "application_id", APPLICATION_ID)
            .map_err(sql_error)?;
        tx.pragma_update(None, "user_version", 1)
            .map_err(sql_error)?;
    } else if id != APPLICATION_ID || version != 1 {
        return Err("Unsupported catalogue trust database.".into());
    }
    let previous: Option<(u32, String)> = tx
        .query_row(
            "SELECT generation,digest FROM trusted_index WHERE id=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(sql_error)?;
    if let Some((old_generation, old_digest)) = previous {
        if !valid_digest(&old_digest) || old_generation == 0 || reject(old_generation, &old_digest)
        {
            return Err("Catalogue rollback or conflicting release rejected.".into());
        }
    } else if id == APPLICATION_ID {
        return Err("Catalogue trust state is missing.".into());
    }
    tx.execute("INSERT INTO trusted_index (id,generation,digest) VALUES (1,?1,?2) ON CONFLICT(id) DO UPDATE SET generation=excluded.generation,digest=excluded.digest", params![generation, digest]).map_err(sql_error)?;
    tx.commit().map_err(sql_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_replay_and_equivocation_after_reopening() {
        let root = tempfile::tempdir().unwrap();
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let c = "c".repeat(64);
        let remember = |g, d: &str| remember_index(root.path(), g, d, 2, &a);
        assert!(remember(1, &a).is_err());
        assert!(remember(2, &b).is_err());
        remember(2, &a).unwrap();
        remember(3, &b).unwrap();
        assert!(remember(2, &a).is_err());
        assert!(remember(3, &c).is_err());
        remember(3, &b).unwrap();
        remember(4, &c).unwrap();
        assert!(remember(3, &b).is_err());
    }

    #[test]
    fn corrupt_state_is_not_reset() {
        let root = tempfile::tempdir().unwrap();
        let a = "a".repeat(64);
        remember_index(root.path(), 1, &a, 1, &a).unwrap();
        let path = root.path().join("catalogue-trust/state.db");
        Connection::open(path)
            .unwrap()
            .execute("DELETE FROM trusted_index", [])
            .unwrap();
        assert!(remember_index(root.path(), 2, &a, 1, &a).is_err());
    }
}
