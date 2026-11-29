use crate::evidence::{read_regular, save_new, visit_evidence, MAX_EVIDENCE};
use crate::{
    configure_at_version, create_private_dir, workspaces, Workspace, WorkspaceSummary,
    APPLICATION_ID, SCHEMA_VERSION,
};
use rusqlite::{
    backup::{Backup, StepResult},
    Connection, OpenFlags,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::{Duration, Instant};
use uuid::Uuid;
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

const MAX_DATABASE: u64 = 256 * 1024 * 1024;
const MAX_ARCHIVE: u64 = 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 2000;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format_version: u32,
    schema_version: i64,
    workspace_id: String,
    database_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    catalogue_sha256: Option<String>,
}

pub(crate) fn snapshot(source: &Connection, destination: &Path) -> Result<(), String> {
    let mut connection = Connection::open(destination).map_err(|e| e.to_string())?;
    {
        let backup = Backup::new(source, &mut connection).map_err(|e| e.to_string())?;
        let mut last_progress = Instant::now();
        let mut remaining = i32::MAX;
        loop {
            if matches!(
                backup.step(256).map_err(|e| e.to_string())?,
                StepResult::Done
            ) {
                break;
            }
            let next = backup.progress().remaining;
            if next < remaining {
                last_progress = Instant::now();
            }
            remaining = next;
            if last_progress.elapsed() > Duration::from_secs(60) {
                return Err("Database snapshot timed out.".into());
            }
            if next == 0 {
                std::thread::yield_now();
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
    connection
        .pragma_update(None, "journal_mode", "DELETE")
        .map_err(|e| e.to_string())?;
    Ok(())
}

type SchemaEntry = (String, String, String, Option<String>);

fn schema(connection: &Connection) -> Result<Vec<SchemaEntry>, String> {
    let mut stmt=connection.prepare("SELECT type,name,tbl_name,sql FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%' ORDER BY type,name").map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

fn validate_database(connection: &Connection, id: &str) -> Result<(), String> {
    connection
        .pragma_update(None, "trusted_schema", false)
        .map_err(|e| e.to_string())?;
    let app: i64 = connection
        .pragma_query_value(None, "application_id", |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if app != APPLICATION_ID || !(8..=SCHEMA_VERSION).contains(&version) {
        return Err("Unsupported or unrelated backup database.".into());
    }
    let mut expected = Connection::open_in_memory().map_err(|e| e.to_string())?;
    configure_at_version(&mut expected, id, "Backup validation", version)
        .map_err(|e| e.to_string())?;
    if schema(connection)? != schema(&expected)? {
        return Err("Backup database schema differs from CertTally.".into());
    }
    let actual: String = connection
        .query_row(
            "SELECT workspace_id FROM workspace_metadata WHERE id=1",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if actual != id {
        return Err("Backup workspace identity mismatch.".into());
    }
    let result: String = connection
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if result != "ok" {
        return Err("Backup database integrity check failed.".into());
    }
    let mut stmt = connection
        .prepare("PRAGMA foreign_key_check")
        .map_err(|e| e.to_string())?;
    if stmt.exists([]).map_err(|e| e.to_string())? {
        return Err("Backup contains broken references.".into());
    }
    Ok(())
}

fn stream_digest(
    mut source: impl Read,
    mut target: impl Write,
    size: u64,
) -> Result<String, String> {
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut count = 0u64;
    loop {
        let n = source.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        count = count.checked_add(n as u64).ok_or("Backup size overflow.")?;
        if count > size {
            return Err("Unexpected backup entry length.".into());
        }
        hash.update(&buffer[..n]);
        target.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
    }
    if count != size {
        return Err("Incomplete backup entry.".into());
    }
    Ok(hex::encode(hash.finalize()))
}

fn bounded_directory(file: &mut File, length: u64) -> Result<(), String> {
    let tail_length = length.min(65_557);
    file.seek(SeekFrom::End(-(tail_length as i64)))
        .map_err(|e| e.to_string())?;
    let mut tail = vec![0; tail_length as usize];
    file.read_exact(&mut tail).map_err(|e| e.to_string())?;
    let end = tail
        .windows(4)
        .enumerate()
        .rev()
        .find_map(|(i, sig)| {
            if sig != b"PK\x05\x06" || i + 22 > tail.len() {
                return None;
            }
            let comment = u16::from_le_bytes([tail[i + 20], tail[i + 21]]) as usize;
            (i + 22 + comment == tail.len()).then_some(i)
        })
        .ok_or("Missing ZIP directory.")?;
    let end_offset = length - tail_length + end as u64;
    let u16_at = |i: usize| u16::from_le_bytes(tail[i..i + 2].try_into().unwrap());
    let u32_at = |i: usize| u32::from_le_bytes(tail[i..i + 4].try_into().unwrap());
    if u16_at(end + 4) != 0 || u16_at(end + 6) != 0 {
        return Err("Unsupported multipart ZIP.".into());
    }
    let mut count = u64::from(u16_at(end + 10));
    let mut size = u64::from(u32_at(end + 12));
    let mut offset = u64::from(u32_at(end + 16));
    let mut boundary = end_offset;
    if end_offset >= 20 {
        file.seek(SeekFrom::Start(end_offset - 20))
            .map_err(|e| e.to_string())?;
        let mut locator = [0; 20];
        file.read_exact(&mut locator).map_err(|e| e.to_string())?;
        if locator.starts_with(b"PK\x06\x07") {
            boundary = u64::from_le_bytes(locator[8..16].try_into().unwrap());
            if boundary.checked_add(56) != Some(end_offset - 20) {
                return Err("Invalid ZIP64 directory.".into());
            }
            file.seek(SeekFrom::Start(boundary))
                .map_err(|e| e.to_string())?;
            let mut record = [0; 56];
            file.read_exact(&mut record).map_err(|e| e.to_string())?;
            if !record.starts_with(b"PK\x06\x06") || record[16..24] != [0; 8] {
                return Err("Invalid ZIP64 directory.".into());
            }
            count = u64::from_le_bytes(record[32..40].try_into().unwrap());
            size = u64::from_le_bytes(record[40..48].try_into().unwrap());
            offset = u64::from_le_bytes(record[48..56].try_into().unwrap());
        }
    }
    if !(2..=MAX_ENTRIES as u64).contains(&count)
        || size > 4 * 1024 * 1024
        || offset.checked_add(size) != Some(boundary)
    {
        return Err("Invalid or oversized ZIP directory.".into());
    }
    file.rewind().map_err(|e| e.to_string())
}

fn start_entry<W: Write + Seek>(
    writer: &mut ZipWriter<W>,
    name: &str,
    size: u64,
) -> Result<(), String> {
    writer
        .start_file(
            name,
            SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored)
                .large_file(size >= u32::MAX as u64)
                .unix_permissions(0o600),
        )
        .map_err(|e| e.to_string())
}

fn entry<W: Write + std::io::Seek>(
    writer: &mut ZipWriter<W>,
    name: &str,
    bytes: &[u8],
) -> Result<(), String> {
    start_entry(writer, name, bytes.len() as u64)?;
    writer.write_all(bytes).map_err(|e| e.to_string())
}

fn extract(archive: &mut ZipArchive<File>, name: &str, limit: u64) -> Result<Vec<u8>, String> {
    let file = archive.by_name(name).map_err(|e| e.to_string())?;
    if !file.is_file() || file.size() > limit || file.size() == 0 {
        return Err("Invalid backup entry size or type.".into());
    }
    let size = file.size();
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 != size || size > limit {
        return Err("Invalid backup entry length.".into());
    }
    Ok(bytes)
}

type OpenBackup = (ZipArchive<File>, Manifest, HashSet<String>);

fn open_backup(path: &Path) -> Result<OpenBackup, String> {
    let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !metadata.file_type().is_file() {
        return Err("Invalid or oversized backup file.".into());
    }
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let length = file.metadata().map_err(|e| e.to_string())?.len();
    bounded_directory(&mut file, length)?;
    let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;
    if archive.len() > MAX_ENTRIES || archive.len() < 2 {
        return Err("Invalid backup entry count.".into());
    }
    let mut names = HashSet::new();
    let mut total = 0_u64;
    let mut ranges = Vec::new();
    for i in 0..archive.len() {
        let item = archive.by_index(i).map_err(|e| e.to_string())?;
        total = total
            .checked_add(item.size())
            .ok_or("Backup size overflow")?;
        let start = item.data_start().ok_or("Invalid ZIP entry offset.")?;
        let end = start
            .checked_add(item.size())
            .ok_or("Backup size overflow.")?;
        ranges.push((start, end));
        if end > length
            || item.size() != item.compressed_size()
            || !item.is_file()
            || item
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 != 0 && mode & 0o170000 != 0o100000)
            || item.compression() != zip::CompressionMethod::Stored
            || item.enclosed_name().is_none()
            || total > length
            || !names.insert(item.name().map_err(|e| e.to_string())?.into_owned())
        {
            return Err("Invalid, duplicate or unsafe backup entry.".into());
        }
    }
    if archive
        .has_overlapping_entries()
        .map_err(|e| e.to_string())?
    {
        return Err("Overlapping ZIP entries.".into());
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair[0].1 > pair[1].0) {
        return Err("Overlapping backup entries.".into());
    }
    let manifest: Manifest = serde_json::from_slice(&extract(&mut archive, "manifest.json", 4096)?)
        .map_err(|e| e.to_string())?;
    if !matches!(manifest.format_version, 1..=3)
        || (manifest.format_version == 3) != manifest.catalogue_sha256.is_some()
        || (manifest.format_version == 3
            && (names.len() != 4
                || !names.contains("evidence.bin")
                || !names.contains("catalogue.json")))
        || (manifest.format_version == 1 && length > MAX_ARCHIVE)
        || (manifest.format_version == 2 && (names.len() != 3 || !names.contains("evidence.bin")))
        || !(8..=SCHEMA_VERSION).contains(&manifest.schema_version)
        || !Uuid::parse_str(&manifest.workspace_id)
            .is_ok_and(|id| id.to_string() == manifest.workspace_id)
    {
        return Err("Unsupported backup format or schema.".into());
    }
    Ok((archive, manifest, names))
}

fn catalogue_entry(archive: &mut ZipArchive<File>, expected: &str) -> Result<Vec<u8>, String> {
    let bytes = extract(archive, "catalogue.json", 64 * 1024 * 1024)?;
    if crate::evidence::digest(&bytes) != expected {
        return Err("Catalogue hash mismatch.".into());
    }
    Ok(bytes)
}

pub(crate) fn bundled_catalogue(path: &Path) -> Result<Vec<u8>, String> {
    let (mut archive, manifest, _) = open_backup(path)?;
    catalogue_entry(
        &mut archive,
        manifest
            .catalogue_sha256
            .as_deref()
            .ok_or("This backup contains no template catalogue.")?,
    )
}

impl Workspace {
    pub fn create_backup(&self, path: &Path) -> Result<(), String> {
        self.backup_with_catalogue(path, None)
    }

    pub fn backup_with_catalogue(
        &self,
        path: &Path,
        catalogue: Option<&crate::templates::TemplateCatalog>,
    ) -> Result<(), String> {
        let catalogue = catalogue.map(|c| c.catalogue_bytes()).transpose()?;
        let staging = tempfile::tempdir_in(&self.directory).map_err(|e| e.to_string())?;
        let db_path = staging.path().join("database.db");
        snapshot(&self.connection, &db_path)?;
        let db_size = fs::metadata(&db_path).map_err(|e| e.to_string())?.len();
        let connection = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| e.to_string())?;
        let id: String = connection
            .query_row(
                "SELECT workspace_id FROM workspace_metadata WHERE id=1",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        validate_database(&connection, &id)?;
        let (count, bytes): (i64, i64) = connection
            .query_row(
                "SELECT count(*),coalesce(sum(size_bytes),0) FROM evidence_files",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|e| e.to_string())?;
        let evidence_bytes = u64::try_from(bytes).map_err(|_| "Invalid evidence size.")?;
        let packed = catalogue.is_some()
            || count > (MAX_ENTRIES - 2) as i64
            || db_size > MAX_DATABASE
            || db_size.saturating_add(evidence_bytes) > MAX_ARCHIVE - 1024 * 1024;
        let manifest = serde_json::to_vec(&Manifest {
            format_version: if catalogue.is_some() {
                3
            } else if packed {
                2
            } else {
                1
            },
            catalogue_sha256: catalogue.as_ref().map(|v| crate::evidence::digest(v)),
            schema_version: SCHEMA_VERSION,
            workspace_id: id,
            database_sha256: stream_digest(
                File::open(&db_path).map_err(|e| e.to_string())?,
                std::io::sink(),
                db_size,
            )?,
        })
        .map_err(|e| e.to_string())?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut output = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        {
            let mut writer = ZipWriter::new(output.as_file_mut());
            entry(&mut writer, "manifest.json", &manifest)?;
            start_entry(&mut writer, "database.db", db_size)?;
            std::io::copy(
                &mut File::open(&db_path).map_err(|e| e.to_string())?,
                &mut writer,
            )
            .map_err(|e| e.to_string())?;
            if packed {
                start_entry(&mut writer, "evidence.bin", evidence_bytes)?;
            }
            visit_evidence(&connection, |item| {
                let name = item.stored_name()?;
                let bytes =
                    read_regular(&self.directory.join("evidence").join(&name), MAX_EVIDENCE)?;
                item.check(&bytes)?;
                if packed {
                    writer.write_all(&bytes).map_err(|e| e.to_string())?;
                } else {
                    entry(&mut writer, &format!("evidence/{name}"), &bytes)?;
                }
                Ok(())
            })?;
            if let Some(bytes) = &catalogue {
                entry(&mut writer, "catalogue.json", bytes)?;
            }
            writer.finish().map_err(|e| e.to_string())?;
        }
        output.as_file().sync_all().map_err(|e| e.to_string())?;
        output
            .persist_noclobber(path)
            .map_err(|e| format!("Choose a new backup filename: {e}"))?;
        Ok(())
    }

    pub fn restore_backup(root: &Path, path: &Path) -> Result<WorkspaceSummary, String> {
        let (mut archive, manifest, mut names) = open_backup(path)?;
        if let Some(expected) = manifest.catalogue_sha256.as_deref() {
            catalogue_entry(&mut archive, expected)?;
            names.remove("catalogue.json");
        }
        let parent = root.join("workspaces");
        create_private_dir(&parent).map_err(|e| e.to_string())?;
        workspaces::directory_is_real(&parent).map_err(|e| e.to_string())?;
        let staging = tempfile::Builder::new()
            .prefix(".restore-")
            .tempdir_in(&parent)
            .map_err(|e| e.to_string())?;
        let db_path = staging.path().join("certtally.db");
        {
            let db = archive.by_name("database.db").map_err(|e| e.to_string())?;
            let size = db.size();
            if size == 0 || (manifest.format_version == 1 && size > MAX_DATABASE) {
                return Err("Invalid backup database size.".into());
            }
            let mut output = File::create_new(&db_path).map_err(|e| e.to_string())?;
            if stream_digest(db, &mut output, size)? != manifest.database_sha256 {
                return Err("Database hash mismatch.".into());
            }
            output.sync_all().map_err(|e| e.to_string())?;
        }
        let connection = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(|e| e.to_string())?;
        let database_version: i64 = connection
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .map_err(|e| e.to_string())?;
        if database_version != manifest.schema_version {
            return Err("Backup manifest schema mismatch.".into());
        }
        validate_database(&connection, &manifest.workspace_id)?;
        let folder = staging.path().join("evidence");
        create_private_dir(&folder).map_err(|e| e.to_string())?;
        names.remove("manifest.json");
        names.remove("database.db");
        if manifest.format_version >= 2 {
            names.remove("evidence.bin");
            let mut payload = archive.by_name("evidence.bin").map_err(|e| e.to_string())?;
            let mut remaining = payload.size();
            visit_evidence(&connection, |item| {
                if !(1..=MAX_EVIDENCE).contains(&item.size_bytes) || item.size_bytes > remaining {
                    return Err("Invalid packed evidence size.".into());
                }
                let name = item.stored_name()?;
                let mut bytes = Vec::new();
                (&mut payload)
                    .take(item.size_bytes)
                    .read_to_end(&mut bytes)
                    .map_err(|e| e.to_string())?;
                item.check(&bytes)?;
                save_new(&folder.join(name), &bytes)?;
                remaining -= item.size_bytes;
                Ok(())
            })?;
            let mut final_byte = [0];
            if remaining != 0 || payload.read(&mut final_byte).map_err(|e| e.to_string())? != 0 {
                return Err("Unexpected packed evidence.".into());
            }
        } else {
            visit_evidence(&connection, |item| {
                let name = item.stored_name()?;
                let entry_name = format!("evidence/{name}");
                if !names.remove(&entry_name) {
                    return Err("Missing evidence in backup.".into());
                }
                let bytes = extract(&mut archive, &entry_name, MAX_EVIDENCE)?;
                item.check(&bytes)?;
                save_new(&folder.join(name), &bytes)
            })?;
        }
        if !names.is_empty() {
            return Err("Unexpected backup entries.".into());
        }
        let old_name: String = connection
            .query_row(
                "SELECT display_name FROM workspace_metadata WHERE id=1",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        let name = format!(
            "{} (restored)",
            old_name.chars().take(105).collect::<String>()
        );
        let id = Uuid::new_v4().to_string();
        connection
            .execute(
                "UPDATE workspace_metadata SET workspace_id=?1,display_name=?2 WHERE id=1",
                rusqlite::params![id, name],
            )
            .map_err(|e| e.to_string())?;
        connection
            .pragma_update(None, "journal_mode", "DELETE")
            .map_err(|e| e.to_string())?;
        connection.close().map_err(|(_, e)| e.to_string())?;
        fs::rename(staging.path(), parent.join(&id)).map_err(|e| e.to_string())?;
        Ok(WorkspaceSummary { id, name })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evidence::digest;

    #[test]
    fn restores_previous_schema_and_migrates_on_open() {
        let root = tempfile::tempdir().unwrap();
        for version in 8..SCHEMA_VERSION {
            let database = root.path().join(format!("v{version}.db"));
            let mut old = Connection::open(&database).unwrap();
            configure_at_version(&mut old, crate::DEFAULT_WORKSPACE_ID, "Old", version).unwrap();
            old.execute(
                "INSERT INTO certifications(id,title,kind) VALUES('c','Synthetic','lifetime')",
                [],
            )
            .unwrap();
            let data = b"fictional previous evidence";
            let evidence_id = Uuid::new_v4().to_string();
            old.execute("INSERT INTO evidence_files(id,certification_id,label,original_name,extension,evidence_type,sha256,size_bytes) VALUES(?1,'c','Proof','proof.txt','txt','other',?2,?3)", rusqlite::params![evidence_id,digest(data),data.len() as i64]).unwrap();
            old.pragma_update(None, "journal_mode", "DELETE").unwrap();
            old.close().unwrap();
            let bytes = fs::read(&database).unwrap();
            let manifest = serde_json::to_vec(&Manifest {
                format_version: 1,
                catalogue_sha256: None,
                schema_version: version,
                workspace_id: crate::DEFAULT_WORKSPACE_ID.into(),
                database_sha256: digest(&bytes),
            })
            .unwrap();
            let archive = root.path().join(format!("v{version}.zip"));
            let mut writer = ZipWriter::new(File::create(&archive).unwrap());
            entry(&mut writer, "manifest.json", &manifest).unwrap();
            entry(&mut writer, "database.db", &bytes).unwrap();
            entry(&mut writer, &format!("evidence/{evidence_id}.txt"), data).unwrap();
            writer.finish().unwrap();
            let restored = Workspace::restore_backup(root.path(), &archive).unwrap();
            let copy = Workspace::open_existing(root.path(), &restored.id).unwrap();
            assert_eq!(copy.schema_version().unwrap(), SCHEMA_VERSION);
            assert_eq!(copy.certifications().unwrap().len(), 1);
            assert_eq!(
                copy.verified_evidence(&evidence_id).unwrap().2.as_slice(),
                data
            );
            assert!(copy
                .evidence_get(&evidence_id)
                .unwrap()
                .verification_url
                .is_none());
        }
    }

    #[test]
    fn backup_preserves_wal_data_and_evidence_in_new_workspace() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        workspace
            .connection
            .execute(
                "INSERT INTO certifications(id,title,kind) VALUES('c','Example','lifetime')",
                [],
            )
            .unwrap();
        let source = root.path().join("evidence.txt");
        fs::write(&source, b"fictional evidence").unwrap();
        let evidence = workspace
            .attach_evidence_with_type("certification", "c", &source, "badge")
            .unwrap();
        workspace
            .update_evidence_details(
                &evidence.id,
                "Example badge",
                "badge",
                None,
                Some("https://example.org/badge"),
            )
            .unwrap();
        let path = root.path().join("backup.zip");
        workspace.create_backup(&path).unwrap();
        assert!(workspace.create_backup(&path).is_err());
        let restored = Workspace::restore_backup(root.path(), &path).unwrap();
        assert_ne!(restored.id, crate::DEFAULT_WORKSPACE_ID);
        let copy = Workspace::open_existing(root.path(), &restored.id).unwrap();
        assert_eq!(
            copy.verified_evidence(&evidence.id).unwrap().2,
            b"fictional evidence"
        );
        let restored_evidence = copy.evidence_get(&evidence.id).unwrap();
        assert_eq!(restored_evidence.evidence_type, "badge");
        assert_eq!(
            restored_evidence.verification_url.as_deref(),
            Some("https://example.org/badge")
        );
        assert!(copy.remove_evidence(&evidence.id).unwrap());
        assert!(workspace.verified_evidence(&evidence.id).is_ok());
    }

    #[test]
    fn rejects_damaged_evidence_and_unexpected_archive_entries() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        workspace
            .connection
            .execute(
                "INSERT INTO certifications(id,title,kind) VALUES('c','Example','lifetime')",
                [],
            )
            .unwrap();
        let source = root.path().join("evidence.txt");
        fs::write(&source, b"fictional evidence").unwrap();
        let item = workspace
            .attach_evidence("certification", "c", &source)
            .unwrap();
        fs::write(
            workspace
                .directory
                .join("evidence")
                .join(item.stored_name().unwrap()),
            b"tampered",
        )
        .unwrap();
        let target = root.path().join("bad.zip");
        assert!(workspace.create_backup(&target).is_err());
        assert!(!target.exists());
        let mut archive = ZipWriter::new(File::create(&target).unwrap());
        entry(&mut archive, "../escape", b"bad").unwrap();
        entry(&mut archive, "manifest.json", b"{}").unwrap();
        archive.finish().unwrap();
        assert!(Workspace::restore_backup(root.path(), &target).is_err());
        assert_eq!(Workspace::list(root.path()).unwrap().len(), 1);
    }
}
