use super::{counts, import_records, open_source, sql, LegacyResult};
use crate::evidence::{digest, read_regular, save_new, Evidence, MAX_EVIDENCE};
use crate::{maintenance::stage_workspace_as, Workspace, WorkspaceSummary};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::{collections::HashMap, path::Path};
use uuid::Uuid;

const MAX_FILES: usize = 5000;
const MAX_TOTAL_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct MigrationResult {
    #[serde(flatten)]
    pub records: LegacyResult,
    pub evidence_imported: usize,
    pub evidence_skipped: usize,
}

pub(super) fn record_mappings(
    workspace: &Workspace,
    certs: &HashMap<i64, String>,
    activities: &HashMap<i64, String>,
) -> Result<(), String> {
    for (kind, entries) in [("certification", certs), ("activity", activities)] {
        let mut stmt = workspace
            .connection
            .prepare("INSERT INTO legacy_mapping VALUES (?1,?2,?3)")
            .map_err(sql)?;
        for (old, new) in entries {
            stmt.execute(params![old, new, kind]).map_err(sql)?;
        }
    }
    Ok(())
}

fn managed_basename(value: &str) -> Option<&str> {
    let name = value.rsplit(['/', '\\']).next()?;
    let (stem, suffix) = name.split_once('.').unwrap_or((name, ""));
    (stem.len() == 32
        && stem.bytes().all(|b| b.is_ascii_hexdigit())
        && suffix.len() <= 16
        && suffix.bytes().all(|b| b.is_ascii_alphanumeric()))
    .then_some(name)
}

fn checked_original_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= 255
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
        && !matches!(name, "." | "..")
}

fn safe_extension(name: &str, bytes: &[u8]) -> String {
    crate::evidence::extension(Path::new(name), bytes)
}

struct LegacyEvidence {
    id: i64,
    owner: i64,
    name: String,
    stored: String,
    expected: Option<String>,
    kind: String,
    notes: Option<String>,
}

fn copy_one(
    workspace: &Workspace,
    directory: &Path,
    item: &LegacyEvidence,
    remaining: u64,
) -> Result<u64, String> {
    let basename = managed_basename(&item.stored).ok_or("Unsupported stored filename")?;
    if !checked_original_name(&item.name) {
        return Err("Invalid original filename".into());
    }
    let expected = item
        .expected
        .as_deref()
        .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("Missing valid original SHA-256")?;
    let owner: Option<(String, String)> = workspace
        .connection
        .query_row(
            "SELECT new_id,kind FROM legacy_mapping WHERE old_id=?1",
            [item.owner],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(sql)?;
    let (owner_id, kind) = owner.ok_or("Missing imported owner")?;
    let path = directory.join(basename);
    let bytes = read_regular(&path, remaining.min(MAX_EVIDENCE))
        .map_err(|_| "Missing, unsafe, empty or oversized evidence file")?;
    let sha256 = digest(&bytes);
    if !sha256.eq_ignore_ascii_case(expected) {
        return Err("Original SHA-256 does not match".into());
    }
    let evidence_type = match item.kind.as_str() {
        "certificate" => "certificate",
        "completion_proof" => "completion",
        "payment_proof" => "payment",
        "email" => "email",
        "screenshot" => "screenshot",
        _ => "other",
    };
    if item.notes.as_ref().is_some_and(|s| {
        s.chars().count() > 20000
            || s.chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    }) {
        return Err("Unsupported evidence description".into());
    }
    let evidence = Evidence {
        id: Uuid::new_v4().to_string(),
        label: item.name.clone(),
        original_name: item.name.clone(),
        extension: safe_extension(&item.name, &bytes),
        evidence_type: evidence_type.into(),
        sha256,
        size_bytes: bytes.len() as u64,
        notes: item.notes.clone(),
        verification_url: None,
    };
    let destination = workspace
        .directory
        .join("evidence")
        .join(evidence.stored_name()?);
    let cert = (kind == "certification").then_some(owner_id.as_str());
    let activity = (kind == "activity").then_some(owner_id.as_str());
    save_new(&destination, &bytes)?;
    if let Err(error) = workspace.connection.execute("INSERT INTO evidence_files(id,certification_id,activity_id,label,original_name,extension,evidence_type,sha256,size_bytes,notes) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)", params![evidence.id,cert,activity,evidence.label,evidence.original_name,evidence.extension,evidence.evidence_type,evidence.sha256,i64::try_from(evidence.size_bytes).map_err(|_|"Invalid evidence size.")?,evidence.notes]) {
        std::fs::remove_file(&destination).map_err(|e| e.to_string())?;
        return Err(sql(error));
    }
    Ok(evidence.size_bytes)
}

fn copy_evidence(
    source: &Connection,
    workspace: &Workspace,
    directory: &Path,
    result: &mut MigrationResult,
) -> Result<(), String> {
    crate::workspaces::directory_is_real(directory).map_err(|e| e.to_string())?;
    let mut statement = source.prepare("SELECT id,credential_id,original_name,stored_path,sha256,evidence_type,description FROM evidence_attachments ORDER BY id").map_err(sql)?;
    let mut rows = statement.query([]).map_err(sql)?;
    let mut total = 0;
    while let Some(row) = rows.next().map_err(sql)? {
        let item = LegacyEvidence {
            id: row.get(0).map_err(sql)?,
            owner: row.get(1).map_err(sql)?,
            name: row.get(2).map_err(sql)?,
            stored: row.get(3).map_err(sql)?,
            expected: row.get(4).map_err(sql)?,
            kind: row.get(5).map_err(sql)?,
            notes: row.get(6).map_err(sql)?,
        };
        let copied = if result.evidence_imported >= MAX_FILES || total >= MAX_TOTAL_BYTES {
            Err("Migration evidence limit reached".into())
        } else {
            copy_one(workspace, directory, &item, MAX_TOTAL_BYTES - total)
        };
        match copied {
            Ok(size) => {
                total += size;
                result.evidence_imported += 1;
            }
            Err(error) => {
                result.evidence_skipped += 1;
                if result.records.warnings.len() < 100 {
                    result
                        .records
                        .warnings
                        .push(format!("Legacy evidence {}: {error}", item.id));
                }
            }
        }
    }
    let files = std::fs::read_dir(workspace.directory.join("evidence"))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    if files.len() != result.evidence_imported {
        return Err("Evidence staging is inconsistent; no workspace was published.".into());
    }
    Ok(())
}

fn source_digest(source: &Connection) -> Result<[u8; 32], String> {
    use rusqlite::types::ValueRef;
    use sha2::{Digest, Sha256};
    fn field(hash: &mut Sha256, tag: u8, value: &[u8]) {
        hash.update([tag]);
        hash.update((value.len() as u64).to_be_bytes());
        hash.update(value);
    }
    let mut hash = Sha256::new();
    for table in [
        "categories",
        "renewal_programs",
        "credentials",
        "payments",
        "cpe_allocations",
        "evidence_attachments",
    ] {
        field(&mut hash, 0, table.as_bytes());
        let mut stmt = source
            .prepare(&format!("SELECT * FROM main.{table} ORDER BY id"))
            .map_err(sql)?;
        let columns = stmt.column_count();
        for name in stmt.column_names() {
            field(&mut hash, 1, name.as_bytes());
        }
        let mut rows = stmt.query([]).map_err(sql)?;
        while let Some(row) = rows.next().map_err(sql)? {
            hash.update([2]);
            for i in 0..columns {
                match row.get_ref(i).map_err(sql)? {
                    ValueRef::Null => field(&mut hash, 3, &[]),
                    ValueRef::Integer(v) => field(&mut hash, 4, &v.to_be_bytes()),
                    ValueRef::Real(v) => field(&mut hash, 5, &v.to_bits().to_be_bytes()),
                    ValueRef::Text(v) => field(&mut hash, 6, v),
                    ValueRef::Blob(v) => field(&mut hash, 7, v),
                }
            }
        }
    }
    Ok(hash.finalize().into())
}

#[derive(Serialize)]
pub struct ImportPreview {
    #[serde(flatten)]
    pub counts: super::LegacyCounts,
    pub certifications: i64,
    pub activities: i64,
    pub previous_profiles: Vec<String>,
}

fn previous_profiles(root: &Path, digest: &str) -> Result<Vec<(String, String, bool)>, String> {
    let parent = root.join("workspaces");
    let entries = match std::fs::read_dir(&parent) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.to_string()),
    };
    crate::workspaces::directory_is_real(&parent).map_err(|e| e.to_string())?;
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let id = entry.file_name().to_string_lossy().into_owned();
        if !Uuid::parse_str(&id).is_ok_and(|v| v.to_string() == id)
            || crate::workspaces::directory_is_real(&entry.path()).is_err()
        {
            continue;
        }
        let path = entry.path().join("certtally.db");
        if !std::fs::symlink_metadata(&path)
            .is_ok_and(|m| m.is_file() && crate::workspace_lifecycle::plain(&m))
        {
            continue;
        }
        let Ok(db) = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        else {
            continue;
        };
        db.pragma_update(None, "trusted_schema", false)
            .map_err(sql)?;
        if let Ok(row) = db.query_row("SELECT display_name,workspace_id,with_evidence FROM workspace_metadata,legacy_import_source WHERE id=1 AND digest=?1 AND workspace_id=?2", params![digest,id], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))) { found.push(row); }
    }
    found.sort();
    Ok(found)
}

pub fn inspect(root: &Path, path: &Path) -> Result<ImportPreview, String> {
    let mut source = open_source(path)?;
    let tx = source.transaction().map_err(sql)?;
    let counts = counts(&tx)?;
    let certifications = tx.query_row("SELECT count(*) FROM credentials WHERE renewable OR kind IN ('renewable_certification','non_expiring_certificate')", [], |r|r.get(0)).map_err(sql)?;
    let previous_profiles = previous_profiles(root, &hex::encode(source_digest(&tx)?))?
        .into_iter()
        .map(|(name, _, _)| name)
        .collect();
    Ok(ImportPreview {
        activities: counts.credentials - certifications,
        certifications,
        counts,
        previous_profiles,
    })
}

pub fn import_with_evidence(
    root: &Path,
    path: &Path,
    evidence_directory: Option<&Path>,
) -> Result<MigrationResult, String> {
    let mut source = open_source(path)?;
    let tx = source.transaction().map_err(sql)?;
    let counts = counts(&tx)?;
    let fingerprint = source_digest(&tx)?;
    let digest = hex::encode(fingerprint);
    let with_evidence = evidence_directory.is_some();
    if let Some((name, _, _)) = previous_profiles(root, &digest)?
        .into_iter()
        .find(|(_, _, has_evidence)| !with_evidence || *has_evidence)
    {
        return Err(format!("This database was already imported into {name}. Open that profile or inspect the database."));
    }
    let mut identity: [u8; 16] = fingerprint[..16].try_into().unwrap();
    if with_evidence {
        identity[15] ^= 1;
    }
    let profile_id = uuid::Builder::from_custom_bytes(identity)
        .into_uuid()
        .to_string();
    let mut result = MigrationResult { records: LegacyResult { id: String::new(), name: String::new(), counts, certifications: 0, activities: 0, warnings: vec!["Review imported dates, credit units, program requirements and currency precision. Legacy issue/expiry dates are not a verified renewal history.".into(), "Category scopes, activity-only relationships and unsupported legacy metadata remain in the original database.".into(), "Legacy CPE allocations are not accepted automatically. Export the allocation review JSON separately and review each claim against issuer rules.".into()] }, evidence_imported: 0, evidence_skipped: 0 };
    let WorkspaceSummary { id, name } =
        stage_workspace_as(root, "Imported CPE Tracker", &profile_id, |workspace| {
            workspace
                .connection
                .execute(
                    "INSERT INTO legacy_import_source VALUES (?1,?2)",
                    params![digest, with_evidence],
                )
                .map_err(sql)?;
            import_records(&tx, workspace, &mut result.records)?;
            if let Some(directory) = evidence_directory {
                copy_evidence(&tx, workspace, directory, &mut result)?;
            } else {
                result.evidence_skipped =
                    usize::try_from(result.records.counts.evidence).map_err(|e| e.to_string())?;
            }
            Ok(())
        })?;
    result.records.id = id;
    result.records.name = name;
    if result.evidence_skipped > 0 {
        result.records.warnings.push(format!(
            "{} attachments were not copied. Keep the original database and evidence directory.",
            result.evidence_skipped
        ));
    }
    Ok(result)
}

pub fn allocation_review(root: &Path, path: &Path) -> Result<Vec<u8>, String> {
    let mut source = open_source(path)?;
    let tx = source.transaction().map_err(sql)?;
    counts(&tx)?;
    let rows = crate::exchange::query_rows(&tx, "SELECT a.id,a.certification_id,c.title AS certification_title,a.activity_id,v.title AS activity_title,a.points_allocated,a.category_for_program,a.status,a.inside_cycle,a.evidence_attached,a.audit_ready,a.created_at FROM cpe_allocations a LEFT JOIN credentials c ON c.id=a.certification_id LEFT JOIN credentials v ON v.id=a.activity_id ORDER BY a.id", true)?;
    let digest = hex::encode(source_digest(&tx)?);
    let mut profiles = Vec::new();
    for (name, id, _) in previous_profiles(root, &digest)? {
        let db = Connection::open_with_flags(
            root.join("workspaces").join(&id).join("certtally.db"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .map_err(sql)?;
        db.pragma_update(None, "trusted_schema", false)
            .map_err(sql)?;
        let mappings = crate::exchange::query_rows(
            &db,
            "SELECT old_id,new_id,kind FROM legacy_mapping ORDER BY old_id",
            false,
        )?;
        profiles.push(serde_json::json!({"id":id,"name":name,"records":mappings}));
    }
    crate::exchange::encode(
        &serde_json::json!({"format":"certtally-legacy-allocation-review","version":1,"review_only":true,"allocations":rows,"source_sha256":digest,"imported_profiles":profiles}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_names_cannot_escape_selected_directory() {
        let name = "0123456789abcdef0123456789abcdef.pdf";
        assert_eq!(managed_basename(&format!("/old/path/{name}")), Some(name));
        assert_eq!(managed_basename(&format!("C:\\old\\{name}")), Some(name));
        assert_eq!(managed_basename("../../passwd"), None);
        assert_eq!(managed_basename("/tmp/"), None);
        assert_eq!(
            managed_basename("0123456789abcdef0123456789abcdef.pdf.exe"),
            None
        );
        assert!(!checked_original_name("../a.pdf"));
    }

    #[test]
    fn evidence_is_verified_before_copying_and_keeps_original_name() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        workspace
            .connection
            .execute(
                "INSERT INTO certifications(id,title,kind) VALUES('c','Example','lifetime')",
                [],
            )
            .unwrap();
        record_mappings(
            &workspace,
            &HashMap::from([(1, "c".into())]),
            &HashMap::new(),
        )
        .unwrap();
        let folder = root.path().join("legacy-evidence");
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("0123456789abcdef0123456789abcdef.pdf");
        let contents = b"%PDF-1.4 example";
        std::fs::write(&file, contents).unwrap();
        let mut item = LegacyEvidence {
            id: 1,
            owner: 1,
            name: "Certificate.pdf".into(),
            stored: "/old/0123456789abcdef0123456789abcdef.pdf".into(),
            expected: Some("0".repeat(64)),
            kind: "certificate".into(),
            notes: None,
        };
        assert!(copy_one(&workspace, &folder, &item, MAX_EVIDENCE).is_err());
        assert!(workspace
            .evidence_list("certification", "c")
            .unwrap()
            .is_empty());
        item.expected = Some(digest(contents));
        assert_eq!(
            copy_one(&workspace, &folder, &item, MAX_EVIDENCE).unwrap(),
            contents.len() as u64
        );
        let items = workspace.evidence_list("certification", "c").unwrap();
        assert_eq!(items[0].original_name, "Certificate.pdf");
        assert_eq!(
            workspace.verified_evidence(&items[0].id).unwrap().2,
            contents
        );
        assert_eq!(std::fs::read(&file).unwrap(), contents);
    }
}
