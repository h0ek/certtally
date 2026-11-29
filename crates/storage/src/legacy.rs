use crate::fees::{Fee, Payment};
use crate::{ActivityRecord, CertificationRecord, Workspace};
use rusqlite::{params, Connection, OpenFlags, Row};
use serde::Serialize;
use std::{collections::HashMap, path::Path};
use uuid::Uuid;

const MAX_DATABASE: u64 = 256 * 1024 * 1024;
const MAX_ROWS: i64 = 50_000;

pub mod migration;

#[derive(Debug, Serialize)]
pub struct LegacyCounts {
    pub credentials: i64,
    pub categories: i64,
    pub programs: i64,
    pub payments: i64,
    pub allocations: i64,
    pub evidence: i64,
}

#[derive(Debug, Serialize)]
pub struct LegacyResult {
    pub id: String,
    pub name: String,
    pub counts: LegacyCounts,
    pub certifications: usize,
    pub activities: usize,
    pub warnings: Vec<String>,
}

fn sql(error: rusqlite::Error) -> String {
    error.to_string()
}

fn open_source(path: &Path) -> Result<Connection, String> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file()
        || !crate::workspace_lifecycle::plain(&meta)
        || meta.len() == 0
        || meta.len() > MAX_DATABASE
    {
        return Err("Select a regular CPE Tracker SQLite database within the size limit.".into());
    }
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(sql)?;
    conn.pragma_update(None, "trusted_schema", false)
        .map_err(sql)?;
    conn.pragma_update(None, "query_only", true).map_err(sql)?;
    conn.busy_timeout(std::time::Duration::from_secs(5))
        .map_err(sql)?;
    let id: i64 = conn
        .pragma_query_value(None, "application_id", |r| r.get(0))
        .map_err(sql)?;
    if id != 0 {
        return Err("Not a legacy CPE Tracker database.".into());
    }
    Ok(conn)
}

fn counts(conn: &Connection) -> Result<LegacyCounts, String> {
    let count = |table: &str| -> Result<i64, String> {
        let regular: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_list WHERE schema='main' AND name=?1 AND type='table')", [table], |r| r.get(0)).map_err(sql)?;
        if !regular {
            return Err(format!("Missing legacy table: {table}"));
        }
        let n: i64 = conn
            .query_row(&format!("SELECT count(*) FROM main.{table}"), [], |r| {
                r.get(0)
            })
            .map_err(sql)?;
        if !(0..=MAX_ROWS).contains(&n) {
            return Err("Legacy table exceeds import limits.".into());
        }
        Ok(n)
    };
    Ok(LegacyCounts {
        credentials: count("credentials")?,
        categories: count("categories")?,
        programs: count("renewal_programs")?,
        payments: count("payments")?,
        allocations: count("cpe_allocations")?,
        evidence: count("evidence_attachments")?,
    })
}

pub fn preview(path: &Path) -> Result<LegacyCounts, String> {
    counts(&open_source(path)?)
}

fn opt(row: &Row<'_>, field: &str) -> Result<Option<String>, String> {
    Ok(row
        .get::<_, Option<String>>(field)
        .map_err(sql)?
        .filter(|s| !s.trim().is_empty()))
}

fn scaled(value: Option<f64>, exponent: u8) -> Result<Option<i64>, String> {
    value
        .map(|value| {
            let raw = value * 10_f64.powi(i32::from(exponent));
            let rounded = raw.round();
            if !raw.is_finite()
                || raw < 0.0
                || rounded > 1_000_000_000_000.0
                || (raw - rounded).abs() > 0.0001
            {
                return Err("Legacy amount cannot be converted without losing precision.".into());
            }
            Ok(rounded as i64)
        })
        .transpose()
}

fn exponent(currency: &str) -> Result<u8, String> {
    match currency {
        "USD" | "EUR" | "PLN" | "GBP" | "CAD" | "AUD" | "CHF" | "SEK" | "NOK" | "DKK" | "CZK"
        | "HUF" | "INR" | "CNY" | "SGD" | "NZD" | "HKD" | "ZAR" | "BRL" => Ok(2),
        "JPY" | "KRW" | "VND" | "CLP" => Ok(0),
        "KWD" | "BHD" | "JOD" | "OMR" | "TND" => Ok(3),
        _ => Err(format!(
            "Review legacy currency precision before import: {currency}"
        )),
    }
}

fn category(workspace: &Workspace, name: Option<&str>) -> Result<Option<i64>, String> {
    let Some(name) = name.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if name.chars().count() > 120 || name.chars().any(char::is_control) {
        return Err("Invalid legacy category name.".into());
    }
    if let Some(id) = crate::records::category_id(&workspace.connection, name).map_err(sql)? {
        return Ok(Some(id));
    }
    Ok(Some(
        workspace
            .create_category(name)
            .map_err(|e| e.to_string())?
            .id,
    ))
}

fn import_records(
    source: &Connection,
    workspace: &mut Workspace,
    result: &mut LegacyResult,
) -> Result<(), String> {
    let mut stmt = source
        .prepare("SELECT name FROM categories ORDER BY id")
        .map_err(sql)?;
    let mut rows = stmt.query([]).map_err(sql)?;
    while let Some(row) = rows.next().map_err(sql)? {
        let _ = category(workspace, opt(row, "name")?.as_deref())?;
    }
    let mut certs = HashMap::<i64, String>::new();
    let mut activities = HashMap::<i64, String>::new();
    let mut programs = HashMap::<i64, String>::new();
    let mut stmt = source.prepare("SELECT id,name,provider,cycle_months,annual_minimum_cpe,cycle_minimum_cpe,fee_amount,fee_currency,fee_cadence,notes,source_url FROM renewal_programs ORDER BY id").map_err(sql)?;
    let mut rows = stmt.query([]).map_err(sql)?;
    while let Some(row) = rows.next().map_err(sql)? {
        let old: i64 = row.get("id").map_err(sql)?;
        let id = Uuid::new_v4().to_string();
        let name: String = row.get("name").map_err(sql)?;
        let annual = scaled(row.get("annual_minimum_cpe").map_err(sql)?, 3)?;
        let cycle = scaled(row.get("cycle_minimum_cpe").map_err(sql)?, 3)?;
        let fee: Option<f64> = row.get("fee_amount").map_err(sql)?;
        let currency = opt(row, "fee_currency")?.map(|s| s.to_ascii_uppercase());
        let (minor, currency, places) = match (fee, currency) {
            (Some(value), Some(code)) => {
                let places = exponent(&code)?;
                (scaled(Some(value), places)?, Some(code), Some(places))
            }
            (None, _) => (None, None, None),
            _ => return Err("Legacy fee amount has no currency.".into()),
        };
        let cadence = opt(row, "fee_cadence")?.unwrap_or_else(|| "unknown".into());
        workspace
            .connection
            .execute(
                "INSERT INTO renewal_programs(id,name,provider) VALUES(?1,?2,?3)",
                params![id, name, opt(row, "provider")?],
            )
            .map_err(sql)?;
        workspace.connection.execute("INSERT INTO program_versions(id,program_id,revision,source_url,cycle_months,credit_unit,cycle_minimum_milli,annual_minimum_milli,fee_cadence,fee_minor,fee_currency,fee_exponent,notes) VALUES(?1,?1,1,?2,?3,'CPE',?4,?5,?6,?7,?8,?9,?10)",params![id,opt(row,"source_url")?,row.get::<_,Option<i64>>("cycle_months").map_err(sql)?,cycle,annual,cadence,minor,currency,places,opt(row,"notes")?]).map_err(sql)?;
        programs.insert(old, id);
    }
    let mut stmt = source
        .prepare("SELECT * FROM credentials ORDER BY id")
        .map_err(sql)?;
    for pass in 0..2 {
        let mut rows = stmt.query([]).map_err(sql)?;
        while let Some(row) = rows.next().map_err(sql)? {
            let old: i64 = row.get("id").map_err(sql)?;
            let kind: String = row.get("kind").map_err(sql)?;
            let renewable: bool = row.get("renewable").map_err(sql)?;
            let lifetime: bool = row.get("does_not_expire").map_err(sql)?;
            if renewable && lifetime {
                return Err(format!(
                    "Legacy credential {old} has contradictory validity flags."
                ));
            }
            let is_cert = renewable
                || matches!(
                    kind.as_str(),
                    "renewable_certification" | "non_expiring_certificate"
                );
            if (pass == 0) != is_cert {
                continue;
            }
            let title: String = row.get("title").map_err(sql)?;
            let cat = category(workspace, opt(row, "personal_category")?.as_deref())?;
            let archived: bool = row.get("archived").map_err(sql)?;
            if is_cert {
                let issued = opt(row, "issue_date")?.or(opt(row, "start_date")?);
                let expires = opt(row, "expiration_date")?;
                let kind = if renewable || kind == "renewable_certification" {
                    "renewable"
                } else if lifetime || expires.is_none() {
                    "lifetime"
                } else {
                    "fixed_expiry"
                };
                let record = CertificationRecord {
                    title,
                    provider: opt(row, "provider")?,
                    kind: kind.into(),
                    issued_on: issued.clone(),
                    expires_on: expires.clone(),
                    credential_id: opt(row, "credential_id")?,
                    certificate_number: opt(row, "certificate_number")?,
                    category_id: cat,
                    url: opt(row, "url")?,
                    notes: opt(row, "notes")?,
                    archived,
                    ..Default::default()
                };
                let saved = workspace
                    .create_certification_with_template(record, None)
                    .map_err(|e| format!("Legacy credential {old}: {e}"))?;
                if kind == "renewable" {
                    if let (Some(start), Some(end)) = (issued, expires) {
                        let program = row
                            .get::<_, Option<i64>>("renewal_program_id")
                            .map_err(sql)?
                            .map(|id| programs.get(&id).cloned().ok_or("Missing legacy program."))
                            .transpose()?;
                        workspace.connection.execute("INSERT INTO renewal_cycles(id,certification_id,program_version_id,starts_on,ends_on,status,notes) VALUES(?1,?2,?3,?4,?5,'recorded','Imported legacy date range; verify actual current cycle and issuer rules.')",params![Uuid::new_v4().to_string(),saved.id,program,start,end]).map_err(sql)?;
                    }
                }
                certs.insert(old, saved.id);
            } else {
                let completed = opt(row, "end_date")?.or(opt(row, "issue_date")?);
                let official = scaled(row.get("official_cpe").map_err(sql)?, 3)?;
                let claimed = scaled(row.get("claimed_cpe").map_err(sql)?, 3)?;
                let related = row
                    .get::<_, Option<i64>>("related_credential_id")
                    .map_err(sql)?
                    .and_then(|id| certs.get(&id).cloned());
                let activity_kind = match kind.as_str() {
                    "course" | "training" | "conference" | "learning_path" | "lab" | "exam"
                    | "workshop" | "webinar" | "publication" | "teaching" | "custom" => {
                        kind.as_str()
                    }
                    _ => "custom",
                };
                let record = ActivityRecord {
                    title,
                    provider: opt(row, "provider")?,
                    kind: activity_kind.into(),
                    status: if completed.is_some() {
                        "completed"
                    } else {
                        "unknown"
                    }
                    .into(),
                    started_on: opt(row, "start_date")?,
                    completed_on: completed,
                    hours_milli: scaled(row.get("duration_hours").map_err(sql)?, 3)?,
                    official_credit_milli: official,
                    official_credit_unit: official.map(|_| "CPE".into()),
                    claimed_credit_milli: claimed,
                    claimed_credit_unit: claimed.map(|_| "CPE".into()),
                    category_id: cat,
                    related_certification_id: related,
                    instructor: opt(row, "instructor")?,
                    location: opt(row, "location")?,
                    delivery_mode: opt(row, "delivery_mode")?,
                    reference: opt(row, "certificate_number")?.or(opt(row, "credential_id")?),
                    url: opt(row, "url")?,
                    notes: opt(row, "notes")?,
                    evidence_required: row.get("evidence_required").map_err(sql)?,
                    archived,
                    ..Default::default()
                };
                let saved = workspace
                    .create_activity_checked(record)
                    .map_err(|e| format!("Legacy activity {old}: {e}"))?;
                activities.insert(old, saved.id);
            }
        }
    }
    let mut stmt = source
        .prepare("SELECT * FROM payments ORDER BY id")
        .map_err(sql)?;
    let mut rows = stmt.query([]).map_err(sql)?;
    while let Some(row) = rows.next().map_err(sql)? {
        let owner: i64 = row.get("credential_id").map_err(sql)?;
        let cert = certs
            .get(&owner)
            .ok_or("Legacy payment is not linked to a certification; review before import.")?;
        let currency = opt(row, "currency")?
            .ok_or("Legacy payment has no currency.")?
            .to_ascii_uppercase();
        let places = exponent(&currency)?;
        let amount = scaled(row.get("amount_due").map_err(sql)?, places)?;
        let paid = scaled(row.get("amount_paid").map_err(sql)?, places)?;
        let fee = Fee {
            id: String::new(),
            title: "Imported legacy fee".into(),
            due_on: opt(row, "due_date")?,
            amount_minor: amount,
            currency,
            exponent: places,
            cycle_id: None,
            notes: opt(row, "notes")?,
            waived: false,
            certification_ids: vec![cert.clone()],
        };
        let fee_id = workspace.save_fee(fee)?;
        if let Some(amount_minor) = paid.filter(|amount| *amount > 0) {
            workspace.save_payment(Payment {
                id: String::new(),
                fee_id,
                paid_on: opt(row, "paid_date")?
                    .ok_or("Legacy payment is missing its payment date.")?,
                amount_minor,
                reference: opt(row, "reference")?,
                notes: None,
            })?;
        }
    }
    result.certifications = certs.len();
    result.activities = activities.len();
    migration::record_mappings(workspace, &certs, &activities)?;
    Ok(())
}

pub fn import(root: &Path, path: &Path) -> Result<LegacyResult, String> {
    Ok(migration::import_with_evidence(root, path, None)?.records)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_numbers_keep_zero_and_reject_rounding() {
        assert_eq!(scaled(Some(1.25), 3).unwrap(), Some(1250));
        assert_eq!(scaled(Some(0.0), 2).unwrap(), Some(0));
        assert_eq!(scaled(None, 2).unwrap(), None);
        assert!(scaled(Some(0.001), 2).is_err());
        assert!(scaled(Some(f64::NAN), 2).is_err());
    }
    #[test]
    fn imports_supported_records_into_new_workspace() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("legacy.db");
        let source = Connection::open(&path).unwrap();
        source.execute_batch(r#"
            CREATE TABLE categories(id INTEGER PRIMARY KEY,name TEXT);
            CREATE TABLE renewal_programs(id INTEGER PRIMARY KEY,name TEXT,provider TEXT,cycle_months INTEGER,annual_minimum_cpe REAL,cycle_minimum_cpe REAL,fee_amount REAL,fee_currency TEXT,fee_cadence TEXT,notes TEXT,source_url TEXT);
            CREATE TABLE credentials(id INTEGER PRIMARY KEY,title TEXT,provider TEXT,kind TEXT,personal_category TEXT,issue_date TEXT,start_date TEXT,end_date TEXT,expiration_date TEXT,credential_id TEXT,certificate_number TEXT,instructor TEXT,delivery_mode TEXT,location TEXT,duration_hours REAL,official_cpe REAL,claimed_cpe REAL,url TEXT,notes TEXT,does_not_expire INTEGER NOT NULL DEFAULT 0,renewable INTEGER NOT NULL DEFAULT 0,evidence_required INTEGER DEFAULT 1,archived INTEGER NOT NULL DEFAULT 0,renewal_program_id INTEGER,related_credential_id INTEGER);
            CREATE TABLE payments(id INTEGER PRIMARY KEY,credential_id INTEGER,due_date TEXT,paid_date TEXT,amount_due REAL,amount_paid REAL,currency TEXT,reference TEXT,notes TEXT);
            CREATE TABLE cpe_allocations(id INTEGER PRIMARY KEY,certification_id INTEGER,activity_id INTEGER,points_allocated REAL,category_for_program TEXT,status TEXT,inside_cycle INTEGER,evidence_attached INTEGER,audit_ready INTEGER,created_at TEXT);
            CREATE TABLE evidence_attachments(id INTEGER PRIMARY KEY);
            INSERT INTO categories VALUES(1,'Learning');
            INSERT INTO renewal_programs VALUES(1,'Program','Example',36,NULL,50,150,'USD','per_cycle',NULL,NULL);
            INSERT INTO credentials(id,title,kind,personal_category,issue_date,expiration_date,renewable,renewal_program_id) VALUES(1,'Example certification','renewable_certification','Learning','2024-01-01','2027-01-01',1,1);
            INSERT INTO credentials(id,title,kind,personal_category,end_date,duration_hours,official_cpe,related_credential_id) VALUES(2,'Example activity','course','Learning','2024-02-01',2.5,0,1);
            INSERT INTO cpe_allocations(id,certification_id,activity_id,points_allocated,status) VALUES(1,1,2,3.75,'accepted');
            INSERT INTO payments VALUES(1,1,'2025-01-01','2024-12-01',150,25,'USD',NULL,NULL);
        "#).unwrap();
        drop(source);
        let before = std::fs::read(&path).unwrap();
        let result = import(root.path(), &path).unwrap();
        assert_eq!((result.certifications, result.activities), (1, 1));
        let workspace = Workspace::open_existing(root.path(), &result.id).unwrap();
        let cert = &workspace.certifications().unwrap()[0];
        let activity = &workspace.activities().unwrap()[0];
        let review: serde_json::Value =
            serde_json::from_slice(&migration::allocation_review(root.path(), &path).unwrap())
                .unwrap();
        assert_eq!(review["allocations"][0]["points_allocated"], 3.75);
        assert_eq!(
            review["imported_profiles"][0]["records"][0]["new_id"],
            cert.id
        );
        assert_eq!(
            review["imported_profiles"][0]["records"][1]["new_id"],
            activity.id
        );
        assert_eq!(review["review_only"], true);
        assert_eq!(activity.hours_milli, Some(2500));
        assert_eq!(activity.official_credit_milli, Some(0));
        assert_eq!(activity.related_certification_id.as_ref(), Some(&cert.id));
        assert_eq!(workspace.renewal_cycles(&cert.id).unwrap().len(), 1);
        assert_eq!(workspace.fees(Some(&cert.id)).unwrap()[0].paid_minor, 2500);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(Workspace::open_default(root.path())
            .unwrap()
            .certifications()
            .unwrap()
            .is_empty());
    }
    #[test]
    fn rejects_unrelated_database_without_creating_workspace() {
        let root = tempfile::tempdir().unwrap();
        let db = root.path().join("unrelated.db");
        Connection::open(&db)
            .unwrap()
            .execute("CREATE TABLE unrelated(id INTEGER)", [])
            .unwrap();
        assert!(import(root.path(), &db).is_err());
        assert!(!root.path().join("workspaces").exists());
    }
}
