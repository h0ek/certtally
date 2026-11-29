use crate::Workspace;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub(crate) const MAX_EVIDENCE: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct Evidence {
    pub id: String,
    pub label: String,
    pub original_name: String,
    pub extension: String,
    pub evidence_type: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub notes: Option<String>,
    pub verification_url: Option<String>,
}

pub(crate) fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub(crate) fn read_regular(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !metadata.is_file() || !crate::workspace_lifecycle::plain(&metadata) {
        return Err("Select a regular file, not a symbolic link.".into());
    }
    let file = File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Not a regular file.".into());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.is_empty() || bytes.len() as u64 > limit {
        return Err("Empty file or file exceeds size limit.".into());
    }
    Ok(bytes)
}

pub(crate) fn save_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    file.write_all(bytes)
        .and_then(|()| file.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    file.persist_noclobber(path)
        .map_err(|e| format!("Choose a new filename: {e}"))?;
    Ok(())
}

pub struct DraftEvidence {
    pub token: String,
    folder: tempfile::TempDir,
    paths: Vec<PathBuf>,
    pub names: Vec<String>,
}

impl DraftEvidence {
    pub fn select(paths: &[PathBuf]) -> Result<Self, String> {
        if !(1..=25).contains(&paths.len()) {
            return Err("Select between 1 and 25 attachments.".into());
        }
        let folder = tempfile::tempdir().map_err(|e| e.to_string())?;
        let mut draft = Self {
            token: Uuid::new_v4().to_string(),
            folder,
            paths: Vec::new(),
            names: Vec::new(),
        };
        let mut total = 0u64;
        for (i, path) in paths.iter().enumerate() {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|n| {
                    !n.is_empty()
                        && n.chars().count() <= 255
                        && !n.chars().any(|c| c.is_control() || c == '/' || c == '\\')
                })
                .ok_or("Invalid attachment name.")?;
            let bytes = read_regular(path, MAX_EVIDENCE.min(256 * 1024 * 1024 - total))?;
            total += bytes.len() as u64;
            let parent = draft.folder.path().join(i.to_string());
            crate::create_private_dir(&parent).map_err(|e| e.to_string())?;
            let file = parent.join(name);
            save_new(&file, &bytes)?;
            draft.paths.push(file);
            draft.names.push(name.into());
        }
        Ok(draft)
    }
    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }
}

impl Workspace {
    pub(crate) fn create_with_files<T>(
        &self,
        kind: &str,
        paths: &[PathBuf],
        types: &[String],
        create: impl FnOnce() -> Result<(String, T), String>,
    ) -> Result<T, String> {
        if !(types.is_empty() || types.len() == paths.len())
            || types.iter().any(|value| !valid_evidence_type(value))
        {
            return Err("Select one valid evidence category for each attachment.".into());
        }
        let tx = self
            .connection
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let (id, record) = create()?;
        let mut copied = Vec::new();
        let result = (|| {
            for (index, path) in paths.iter().enumerate() {
                let category = types.get(index).map(String::as_str).unwrap_or("other");
                let item = self.attach_evidence_with_type(kind, &id, path, category)?;
                copied.push(self.directory.join("evidence").join(item.stored_name()?));
            }
            tx.commit().map_err(|e| e.to_string())
        })();
        if let Err(e) = result {
            for path in copied {
                fs::remove_file(path)
                    .map_err(|cleanup| format!("{e}. Attachment cleanup: {cleanup}"))?;
            }
            return Err(e);
        }
        Ok(record)
    }

    pub fn create_activity_with_files(
        &self,
        record: crate::ActivityRecord,
        paths: &[PathBuf],
    ) -> Result<crate::ActivityRecord, String> {
        self.create_activity_with_typed_files(record, paths, &[])
    }

    pub fn create_activity_with_typed_files(
        &self,
        record: crate::ActivityRecord,
        paths: &[PathBuf],
        types: &[String],
    ) -> Result<crate::ActivityRecord, String> {
        self.create_with_files("activity", paths, types, || {
            let record = self.create_activity_checked(record)?;
            Ok((record.id.clone(), record))
        })
    }
}

impl Evidence {
    pub(crate) fn stored_name(&self) -> Result<String, String> {
        if !Uuid::parse_str(&self.id).is_ok_and(|id| id.to_string() == self.id)
            || !matches!(
                self.extension.as_str(),
                "pdf" | "png" | "jpg" | "jpeg" | "webp" | "txt" | "bin"
            )
        {
            return Err("Invalid evidence identity.".into());
        }
        Ok(format!("{}.{}", self.id, self.extension))
    }
    pub(crate) fn check(&self, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() as u64 != self.size_bytes || digest(bytes) != self.sha256 {
            return Err(format!("Evidence integrity check failed: {}", self.label));
        }
        Ok(())
    }
}

fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Evidence> {
    Ok(Evidence {
        id: row.get(0)?,
        label: row.get(1)?,
        original_name: row.get(2)?,
        extension: row.get(3)?,
        evidence_type: row.get(4)?,
        sha256: row.get(5)?,
        size_bytes: u64::try_from(row.get::<_, i64>(6)?)
            .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(6, -1))?,
        notes: row.get(7)?,
        verification_url: row.get(8)?,
    })
}

pub(crate) fn all_evidence(connection: &rusqlite::Connection) -> Result<Vec<Evidence>, String> {
    let mut items = Vec::new();
    visit_evidence(connection, |item| {
        items.push(item);
        Ok(())
    })?;
    Ok(items)
}
pub(crate) fn visit_evidence(
    connection: &rusqlite::Connection,
    mut visit: impl FnMut(Evidence) -> Result<(), String>,
) -> Result<(), String> {
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|e| e.to_string())?;
    let query = if version < 10 {
        "SELECT id,label,original_name,extension,evidence_type,sha256,size_bytes,notes,NULL FROM evidence_files ORDER BY id"
    } else {
        "SELECT id,label,original_name,extension,evidence_type,sha256,size_bytes,notes,verification_url FROM evidence_files ORDER BY id"
    };
    let mut stmt = connection.prepare(query).map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], from_row).map_err(|e| e.to_string())?;
    for row in rows {
        visit(row.map_err(|e| e.to_string())?)?;
    }
    Ok(())
}

type Owners<'a> = (Option<&'a str>, Option<&'a str>, Option<&'a str>);

fn owner<'a>(kind: &str, id: &'a str) -> Result<Owners<'a>, String> {
    if id.is_empty() {
        return Err("Missing evidence owner.".into());
    }
    match kind {
        "certification" => Ok((Some(id), None, None)),
        "activity" => Ok((None, Some(id), None)),
        "fee" => Ok((None, None, Some(id))),
        _ => Err("Invalid evidence owner.".into()),
    }
}

fn valid_webp(bytes: &[u8]) -> bool {
    if bytes.len() < 20 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return false;
    }
    let riff_size = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as u64;
    if riff_size + 8 != bytes.len() as u64 {
        return false;
    }
    let mut offset = 12;
    let mut image = false;
    let mut first = true;
    while offset < bytes.len() {
        let Some(header) = bytes.get(offset..offset + 8) else {
            return false;
        };
        let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        let Some(end) = (offset + 8).checked_add(size) else {
            return false;
        };
        let Some(data) = bytes.get(offset + 8..end) else {
            return false;
        };
        if first && !matches!(&header[..4], b"VP8 " | b"VP8L" | b"VP8X") {
            return false;
        }
        first = false;
        match &header[..4] {
            b"VP8 " if data.len() >= 10 && data[0] & 1 == 0 && data[3..6] == [0x9d, 0x01, 0x2a] => {
                image = true
            }
            b"VP8L" if data.len() >= 5 && data[0] == 0x2f && data[4] >> 5 == 0 => image = true,
            b"VP8X" if data.len() != 10 => return false,
            b"ANMF" if data.len() >= 16 => image = true,
            b"VP8 " | b"VP8L" | b"ANMF" => return false,
            _ => {}
        }
        if (size & 1) != 0 && bytes.get(end) != Some(&0) {
            return false;
        }
        offset = end + (size & 1);
    }
    image
}

fn valid_evidence_type(kind: &str) -> bool {
    matches!(
        kind,
        "certificate"
            | "completion"
            | "attendance"
            | "badge"
            | "payment"
            | "email"
            | "screenshot"
            | "other"
    )
}

pub(crate) fn extension(path: &Path, bytes: &[u8]) -> String {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let valid = match ext.as_str() {
        "pdf" => bytes.starts_with(b"%PDF-"),
        "png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" | "jpeg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        "webp" => valid_webp(bytes),
        "txt" => std::str::from_utf8(bytes).is_ok() && !bytes.contains(&0),
        _ => false,
    };
    if valid {
        ext
    } else {
        "bin".into()
    }
}

impl Workspace {
    pub fn evidence_list(&self, kind: &str, id: &str) -> Result<Vec<Evidence>, String> {
        let (cert, activity, fee) = owner(kind, id)?;
        let mut stmt=self.connection.prepare("SELECT id,label,original_name,extension,evidence_type,sha256,size_bytes,notes,verification_url FROM evidence_files WHERE certification_id=?1 OR activity_id=?2 OR fee_id=?3 ORDER BY label,id").map_err(|e|e.to_string())?;
        let rows = stmt
            .query_map(params![cert, activity, fee], from_row)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
    }
    pub fn evidence_get(&self, id: &str) -> Result<Evidence, String> {
        self.connection.query_row("SELECT id,label,original_name,extension,evidence_type,sha256,size_bytes,notes,verification_url FROM evidence_files WHERE id=?1",[id],from_row).optional().map_err(|e|e.to_string())?.ok_or_else(||"Evidence no longer exists.".into())
    }
    pub fn attach_evidence(&self, kind: &str, id: &str, path: &Path) -> Result<Evidence, String> {
        self.attach_evidence_with_type(
            kind,
            id,
            path,
            if kind == "fee" { "payment" } else { "other" },
        )
    }
    pub fn attach_evidence_with_type(
        &self,
        kind: &str,
        id: &str,
        path: &Path,
        evidence_type: &str,
    ) -> Result<Evidence, String> {
        if !valid_evidence_type(evidence_type) {
            return Err("Invalid evidence type.".into());
        }
        let (cert, activity, fee) = owner(kind, id)?;
        let original_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("Invalid filename.")?
            .to_owned();
        if original_name.is_empty()
            || original_name.chars().count() > 255
            || original_name
                .chars()
                .any(|c| c.is_control() || c == '\\' || c == '/')
        {
            return Err("Invalid filename.".into());
        }
        let bytes = read_regular(path, MAX_EVIDENCE)?;
        let evidence = Evidence {
            id: Uuid::new_v4().to_string(),
            label: original_name.clone(),
            original_name,
            extension: extension(path, &bytes),
            evidence_type: evidence_type.into(),
            sha256: digest(&bytes),
            size_bytes: bytes.len() as u64,
            notes: None,
            verification_url: None,
        };
        let stored = self
            .directory
            .join("evidence")
            .join(evidence.stored_name()?);
        save_new(&stored, &bytes)?;
        let inserted=self.connection.execute("INSERT INTO evidence_files(id,certification_id,activity_id,fee_id,label,original_name,extension,evidence_type,sha256,size_bytes,notes) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",params![evidence.id,cert,activity,fee,evidence.label,evidence.original_name,evidence.extension,evidence.evidence_type,evidence.sha256,i64::try_from(evidence.size_bytes).map_err(|_|"Invalid evidence size.")?,evidence.notes]);
        if let Err(error) = inserted {
            let _ = fs::remove_file(stored);
            return Err(error.to_string());
        }
        Ok(evidence)
    }
    pub fn update_evidence(
        &self,
        id: &str,
        label: &str,
        kind: &str,
        notes: Option<&str>,
    ) -> Result<(), String> {
        let existing = self.evidence_get(id)?;
        self.update_evidence_details(id, label, kind, notes, existing.verification_url.as_deref())
    }
    pub fn update_evidence_details(
        &self,
        id: &str,
        label: &str,
        kind: &str,
        notes: Option<&str>,
        verification_url: Option<&str>,
    ) -> Result<(), String> {
        if !valid_evidence_type(kind) {
            return Err("Invalid evidence type.".into());
        }
        if verification_url.is_some_and(|url| {
            !url.starts_with("https://")
                || url.trim() != url
                || !certtally_core::templates::valid_https_url(url)
        }) {
            return Err("Enter a valid HTTPS verification URL without credentials.".into());
        }
        if label.trim().is_empty()
            || label.chars().count() > 255
            || label.chars().any(char::is_control)
            || notes.is_some_and(|s| {
                s.chars().count() > 20000
                    || s.chars()
                        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            })
        {
            return Err("Invalid evidence details.".into());
        }
        if self.connection.execute("UPDATE evidence_files SET label=?2,evidence_type=?3,notes=?4,verification_url=?5 WHERE id=?1",params![id,label.trim(),kind,notes,verification_url]).map_err(|e|e.to_string())?!=1{return Err("Evidence no longer exists.".into());}
        Ok(())
    }
    pub fn verified_evidence(&self, id: &str) -> Result<(Evidence, PathBuf, Vec<u8>), String> {
        let evidence = self.evidence_get(id)?;
        let path = self
            .directory
            .join("evidence")
            .join(evidence.stored_name()?);
        let bytes = read_regular(&path, MAX_EVIDENCE)?;
        evidence.check(&bytes)?;
        Ok((evidence, path, bytes))
    }
    pub fn remove_evidence(&self, id: &str) -> Result<bool, String> {
        let evidence = self.evidence_get(id)?;
        let path = self
            .directory
            .join("evidence")
            .join(evidence.stored_name()?);
        if self
            .connection
            .execute("DELETE FROM evidence_files WHERE id=?1", [id])
            .map_err(|e| e.to_string())?
            != 1
        {
            return Err("Evidence no longer exists.".into());
        }
        match fs::remove_file(path) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
            Err(_) => Ok(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn webp_badge_metadata_round_trips_and_rejects_bad_inputs() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        workspace
            .connection
            .execute(
                "INSERT INTO certifications(id,title,kind) VALUES('c','Example','lifetime')",
                [],
            )
            .unwrap();
        let path = root.path().join("badge.webp");
        let bytes = include_bytes!("test_data/badge.webp");
        fs::write(&path, bytes).unwrap();
        let item = workspace
            .attach_evidence_with_type("certification", "c", &path, "badge")
            .unwrap();
        assert_eq!(item.extension, "webp");
        assert_eq!(item.evidence_type, "badge");
        assert_eq!(
            workspace.verified_evidence(&item.id).unwrap().2.as_slice(),
            bytes.as_slice()
        );
        let url = "https://example.org/badge/fictional";
        workspace
            .update_evidence_details(
                &item.id,
                "Digital badge",
                "badge",
                Some("Synthetic"),
                Some(url),
            )
            .unwrap();
        for bad in [
            "javascript:alert(1)",
            "http://example.org",
            "https://user@example.org",
            " https://example.org",
            "https://",
        ] {
            assert!(workspace
                .update_evidence_details(&item.id, "Bad", "other", None, Some(bad))
                .is_err());
        }
        assert_eq!(
            workspace
                .evidence_get(&item.id)
                .unwrap()
                .verification_url
                .as_deref(),
            Some(url)
        );
        workspace
            .update_evidence(&item.id, "Renamed", "attendance", None)
            .unwrap();
        assert_eq!(
            workspace
                .evidence_get(&item.id)
                .unwrap()
                .verification_url
                .as_deref(),
            Some(url)
        );
        workspace
            .update_evidence_details(&item.id, "Renamed", "attendance", None, None)
            .unwrap();
        assert!(workspace
            .evidence_get(&item.id)
            .unwrap()
            .verification_url
            .is_none());
        assert!(workspace
            .attach_evidence_with_type("certification", "c", &path, "invalid")
            .is_err());
        fs::write(&path, b"RIFF\x04\0\0\0WEBP").unwrap();
        assert_eq!(
            workspace
                .attach_evidence("certification", "c", &path)
                .unwrap()
                .extension,
            "bin"
        );
    }

    #[test]
    fn draft_file_categories_remain_attached_to_the_selected_bytes() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        let paths = [
            root.path().join("first.txt"),
            root.path().join("second.txt"),
        ];
        for (i, p) in paths.iter().enumerate() {
            fs::write(p, format!("Synthetic {i}")).unwrap();
        }
        let record = crate::ActivityRecord {
            title: "Categories".into(),
            kind: "course".into(),
            status: "unknown".into(),
            ..Default::default()
        };
        assert!(workspace
            .create_activity_with_typed_files(record.clone(), &paths, &["attendance".into()])
            .is_err());
        assert!(workspace.activities().unwrap().is_empty());
        let saved = workspace
            .create_activity_with_typed_files(
                record,
                &paths,
                &["attendance".into(), "badge".into()],
            )
            .unwrap();
        let mut pairs = workspace
            .evidence_list("activity", &saved.id)
            .unwrap()
            .into_iter()
            .map(|e| (e.original_name, e.evidence_type))
            .collect::<Vec<_>>();
        pairs.sort();
        assert_eq!(
            pairs,
            vec![
                ("first.txt".into(), "attendance".into()),
                ("second.txt".into(), "badge".into())
            ]
        );
    }

    #[test]
    fn evidence_is_copied_verified_and_scoped() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        workspace
            .connection
            .execute(
                "INSERT INTO certifications(id,title,kind) VALUES('c','Example','lifetime')",
                [],
            )
            .unwrap();
        let path = root.path().join("proof.txt");
        fs::write(&path, b"example only").unwrap();
        assert!(workspace
            .attach_evidence("certification", "missing", &path)
            .is_err());
        let item = workspace
            .attach_evidence("certification", "c", &path)
            .unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(
            workspace.evidence_list("certification", "c").unwrap().len(),
            1
        );
        assert_eq!(
            workspace.verified_evidence(&item.id).unwrap().2,
            b"example only"
        );
        let other = Workspace::create(root.path(), "Other").unwrap();
        let other = Workspace::open_existing(root.path(), &other.id).unwrap();
        assert!(other.evidence_get(&item.id).is_err());
        workspace
            .update_evidence(&item.id, "Renamed", "certificate", None)
            .unwrap();
        assert_eq!(workspace.evidence_get(&item.id).unwrap().label, "Renamed");
        assert!(workspace.remove_evidence(&item.id).unwrap());
        assert!(workspace.evidence_get(&item.id).is_err());
    }
}
