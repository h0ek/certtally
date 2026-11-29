use crate::{Workspace, SCHEMA_VERSION};
use rusqlite::{types::ValueRef, Connection};
use serde_json::{Map, Value};

const MAX_ROWS: usize = 50_000;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const TABLES: &[&str] = &[
    "cycle_corrections",
    "cycle_voids",
    "cycle_renewal_origins",
    "legacy_import_source",
    "legacy_mapping",
    "claim_source_reviews",
    "cycle_credit_grace",
    "independent_credit_periods",
    "workspace_metadata",
    "categories",
    "renewal_programs",
    "program_versions",
    "certifications",
    "renewal_cycles",
    "activities",
    "credential_events",
    "certification_template_snapshots",
    "cycle_template_snapshots",
    "cpe_claims",
    "cycle_category_caps",
    "claim_category_assignments",
    "cycle_renewal_routes",
    "claim_history",
    "fee_obligations",
    "fee_amf",
    "fee_certifications",
    "fee_payments",
    "evidence_files",
];

pub fn save_export(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_BYTES {
        return Err("JSON export exceeds 64 MiB.".into());
    }
    crate::evidence::save_new(path, bytes)
}

pub(crate) fn encode(value: &Value) -> Result<Vec<u8>, String> {
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_BYTES {
        return Err("JSON export exceeds 64 MiB. Use a workspace backup instead.".into());
    }
    Ok(bytes)
}

pub(crate) fn query_rows(
    connection: &Connection,
    query: &str,
    allow_real: bool,
) -> Result<Vec<Value>, String> {
    let mut stmt = connection.prepare(query).map_err(|e| e.to_string())?;
    let columns: Vec<String> = stmt.column_names().map(str::to_owned).collect();
    let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
    let mut output = Vec::new();
    let mut size = 0_usize;
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        if output.len() >= MAX_ROWS {
            return Err("JSON export exceeds 50,000 rows per table.".into());
        }
        let mut item = Map::new();
        for (index, name) in columns.iter().enumerate() {
            let value = match row.get_ref(index).map_err(|e| e.to_string())? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(v) => Value::from(v),
                ValueRef::Text(v) => Value::String(
                    std::str::from_utf8(v)
                        .map_err(|_| "Invalid UTF-8 in export source")?
                        .to_owned(),
                ),
                ValueRef::Real(v) if allow_real => {
                    Value::Number(serde_json::Number::from_f64(v).ok_or("Invalid legacy number")?)
                }
                _ => return Err("Unsupported data type in JSON export.".into()),
            };
            item.insert(name.clone(), value);
        }
        let item = Value::Object(item);
        size = size.saturating_add(encode(&item)?.len() + 1);
        if size > MAX_BYTES {
            return Err("JSON export exceeds 64 MiB.".into());
        }
        output.push(item);
    }
    Ok(output)
}

impl Workspace {
    pub fn export_workspace_json(&self) -> Result<Vec<u8>, String> {
        let tx = self
            .connection
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let mut tables = Map::new();
        let mut size = 0_usize;
        for &table in TABLES {
            let rows = Value::Array(query_rows(
                &tx,
                &format!("SELECT * FROM {table} ORDER BY rowid"),
                false,
            )?);
            size = size.saturating_add(encode(&rows)?.len());
            if size > MAX_BYTES {
                return Err("JSON export exceeds 64 MiB. Use a workspace backup instead.".into());
            }
            tables.insert(table.into(), rows);
        }
        encode(
            &serde_json::json!({"format":"certtally-workspace-data","version":1,"schema_version":SCHEMA_VERSION,"includes_evidence_contents":false,"restorable":false,"tables":tables}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_raw_records_and_relationships_without_modifying_workspace() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        workspace
            .connection
            .execute(
                "INSERT INTO certifications(id,title,kind) VALUES('c','Example','lifetime')",
                [],
            )
            .unwrap();
        workspace
            .connection
            .execute(
                "INSERT INTO activities(id,title,kind,hours_milli) VALUES('a','Course','course',0)",
                [],
            )
            .unwrap();
        let exported: Value =
            serde_json::from_slice(&workspace.export_workspace_json().unwrap()).unwrap();
        assert_eq!(exported["tables"]["certifications"][0]["id"], "c");
        assert_eq!(exported["tables"]["activities"][0]["hours_milli"], 0);
        assert!(exported["tables"]["activities"][0]["official_credit_milli"].is_null());
        assert_eq!(exported["includes_evidence_contents"], false);
        assert_eq!(exported["tables"].as_object().unwrap().len(), TABLES.len());
        assert_eq!(workspace.certifications().unwrap().len(), 1);
    }
}
