use crate::{activity_details::validate_activity, ActivityRecord, Workspace};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

pub const MAX_TRANSFER_BYTES: usize = 8 * 1024 * 1024;
const MAX_ROWS: usize = 5000;
const CSV_MARKER: &str = "certtally_csv_v1";
const CSV_FIELDS: &[&str] = &[
    "id",
    "title",
    "provider",
    "kind",
    "status",
    "started_on",
    "completed_on",
    "hours_milli",
    "official_credit_milli",
    "official_credit_unit",
    "claimed_credit_milli",
    "claimed_credit_unit",
    "category",
    "related_certification_id",
    "instructor",
    "location",
    "delivery_mode",
    "reference",
    "url",
    "notes",
    "evidence_required",
    "archived",
];

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivityEntry {
    pub record: ActivityRecord,
    pub category: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivityPack {
    pub format: String,
    pub version: u32,
    pub entries: Vec<ActivityEntry>,
    pub omitted_awards: usize,
}

#[derive(Debug, Serialize)]
pub struct ImportResult {
    pub inserted: usize,
    pub unchanged: usize,
    pub new_categories: usize,
}

fn sql(error: rusqlite::Error) -> String {
    error.to_string()
}

impl ActivityPack {
    fn new(entries: Vec<ActivityEntry>, omitted_awards: usize) -> Self {
        Self {
            format: "certtally-activities".into(),
            version: 1,
            entries,
            omitted_awards,
        }
    }

    pub fn from_bytes(bytes: &[u8], csv: bool) -> Result<Self, String> {
        if bytes.len() > MAX_TRANSFER_BYTES {
            return Err("Activity file exceeds 8 MiB.".into());
        }
        let text = std::str::from_utf8(bytes)
            .map_err(|_| "Activity file must be UTF-8.")?
            .trim_start_matches('\u{feff}');
        let pack = if csv {
            parse_csv(text)?
        } else {
            serde_json::from_str(text).map_err(|e| e.to_string())?
        };
        pack.validate()?;
        if serde_json::to_vec(&pack).map_err(|e| e.to_string())?.len() > MAX_TRANSFER_BYTES {
            return Err("Decoded activity data exceeds 8 MiB.".into());
        }
        Ok(pack)
    }

    fn validate(&self) -> Result<(), String> {
        if self.format != "certtally-activities"
            || self.version != 1
            || self.entries.len() > MAX_ROWS
        {
            return Err("Unsupported activity file or more than 5,000 rows.".into());
        }
        let mut ids = HashSet::new();
        for (index, entry) in self.entries.iter().enumerate() {
            let record = &entry.record;
            if record.category_id.is_some()
                || record.id.len() > 128
                || record
                    .id
                    .chars()
                    .any(|c| c.is_control() || c.is_whitespace())
            {
                return Err(format!(
                    "Row {}: invalid portable activity identity or category ID.",
                    index + 1
                ));
            }
            if !record.id.is_empty() && !ids.insert(&record.id) {
                return Err(format!("Row {}: duplicate activity ID.", index + 1));
            }
            if entry.category.as_deref().is_some_and(|s| {
                s.trim() != s
                    || s.is_empty()
                    || s.chars().count() > 120
                    || s.chars().any(char::is_control)
            }) {
                return Err(format!("Row {}: invalid category.", index + 1));
            }
            validate_activity(record).map_err(|e| format!("Row {}: {e}", index + 1))?;
        }
        Ok(())
    }
}

fn csv_rows(text: &str) -> Result<Vec<Vec<String>>, String> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut closed = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                    closed = true;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if field.is_empty() && !closed => quoted = true,
            ',' => {
                row.push(std::mem::take(&mut field));
                closed = false;
            }
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                closed = false;
                if rows.len() > MAX_ROWS + 1 {
                    return Err("Too many CSV rows.".into());
                }
            }
            _ if closed || c == '"' => return Err("Invalid CSV quoting.".into()),
            _ => field.push(c),
        }
        if row.len() > 32 {
            return Err("Too many CSV columns.".into());
        }
    }
    if quoted {
        return Err("Unclosed CSV field.".into());
    }
    if !field.is_empty() || !row.is_empty() || closed {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}

fn parse_csv(text: &str) -> Result<ActivityPack, String> {
    let mut rows = csv_rows(text)?.into_iter();
    let header = rows.next().ok_or("Missing CSV header.")?;
    let mut seen = HashSet::new();
    let marked = header.iter().any(|key| key == CSV_MARKER);
    let default = serde_json::to_value(ActivityRecord::default()).map_err(|e| e.to_string())?;
    let fields = default.as_object().ok_or("Invalid activity structure.")?;
    for key in &header {
        if key == "category_id"
            || (!fields.contains_key(key) && key != "category" && key != CSV_MARKER)
            || !seen.insert(key.as_str())
        {
            return Err(format!("Unknown or duplicate CSV column: {key}"));
        }
    }
    for key in ["title", "kind", "status"] {
        if !seen.contains(key) {
            return Err(format!("Missing CSV column: {key}"));
        }
    }
    let mut entries = Vec::new();
    for (index, row) in rows.enumerate() {
        if row.len() == 1 && row[0].is_empty() {
            continue;
        }
        if row.len() != header.len() {
            return Err(format!(
                "CSV row {} has the wrong number of columns.",
                index + 2
            ));
        }
        let mut values = fields.clone();
        let mut category = None;
        for (key, value) in header.iter().zip(row) {
            if key == CSV_MARKER {
                if value != "1" {
                    return Err(format!(
                        "CSV row {}: invalid CertTally CSV version.",
                        index + 2
                    ));
                }
                continue;
            }
            let (value, escaped) = if marked && value.starts_with('\'') {
                (value[1..].to_owned(), true)
            } else {
                (value, false)
            };
            if key == "category" {
                category = (!value.is_empty() || escaped).then_some(value);
                continue;
            }
            let field = match key.as_str() {
                "id" | "title" | "kind" | "status" => serde_json::Value::String(value),
                "hours_milli" | "official_credit_milli" | "claimed_credit_milli" => {
                    if value.is_empty() {
                        serde_json::Value::Null
                    } else {
                        serde_json::Value::from(value.parse::<i64>().map_err(|_| {
                            format!("CSV row {}: invalid integer in {key}.", index + 2)
                        })?)
                    }
                }
                "archived" | "evidence_required" => match value.as_str() {
                    "true" | "1" => serde_json::Value::Bool(true),
                    "false" | "0" => serde_json::Value::Bool(false),
                    "" if key == "archived" => serde_json::Value::Bool(false),
                    "" => serde_json::Value::Null,
                    _ => return Err(format!("CSV row {}: invalid boolean in {key}.", index + 2)),
                },
                _ => {
                    if value.is_empty() && !escaped {
                        serde_json::Value::Null
                    } else {
                        serde_json::Value::String(value)
                    }
                }
            };
            values.insert(key.clone(), field);
        }
        let record =
            serde_json::from_value(serde_json::Value::Object(values)).map_err(|e| e.to_string())?;
        entries.push(ActivityEntry { record, category });
    }
    Ok(ActivityPack::new(entries, 0))
}

fn push_csv_cell(output: &mut String, value: &str) {
    output.push('"');
    for c in value.chars() {
        if c == '"' {
            output.push('"');
        }
        output.push(c);
    }
    output.push('"');
}

fn csv_text(value: &str) -> String {
    let first = value
        .trim_start_matches(|c: char| c.is_whitespace() || c.is_control() || c == '\u{feff}')
        .chars()
        .next();
    if value.is_empty()
        || value.starts_with('\'')
        || value.starts_with(&['\t', '\r', '\n'][..])
        || matches!(
            first,
            Some('=' | '+' | '-' | '@' | '＝' | '＋' | '－' | '＠')
        )
    {
        format!("'{value}")
    } else {
        value.to_owned()
    }
}

fn encode_csv(pack: &ActivityPack) -> Result<Vec<u8>, String> {
    let mut output = String::from(CSV_MARKER);
    for key in CSV_FIELDS {
        output.push(',');
        output.push_str(key);
    }
    output.push_str("\r\n");
    for entry in &pack.entries {
        let fields = serde_json::to_value(&entry.record).map_err(|e| e.to_string())?;
        output.push('1');
        for &key in CSV_FIELDS {
            output.push(',');
            if key == "category" {
                if let Some(value) = &entry.category {
                    push_csv_cell(&mut output, &csv_text(value));
                }
                continue;
            }
            match fields.get(key).ok_or("Missing activity export field.")? {
                serde_json::Value::Null => {}
                serde_json::Value::String(value) => push_csv_cell(&mut output, &csv_text(value)),
                serde_json::Value::Number(value) => push_csv_cell(&mut output, &value.to_string()),
                serde_json::Value::Bool(value) => {
                    push_csv_cell(&mut output, if *value { "true" } else { "false" })
                }
                _ => return Err("Unsupported activity export field.".into()),
            }
        }
        output.push_str("\r\n");
        if output.len() > MAX_TRANSFER_BYTES {
            return Err("Activity CSV exceeds 8 MiB. Use workspace backup instead.".into());
        }
    }
    Ok(output.into_bytes())
}

impl Workspace {
    fn activity_pack(&self) -> Result<ActivityPack, String> {
        let tx = self.connection.unchecked_transaction().map_err(sql)?;
        let mut stmt=tx.prepare("SELECT activity_id FROM credential_events WHERE kind='awarded' AND activity_id IS NOT NULL").map_err(sql)?;
        let awards = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(sql)?
            .collect::<rusqlite::Result<HashSet<_>>>()
            .map_err(sql)?;
        let categories = self
            .categories()
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|c| (c.id, c.name))
            .collect::<HashMap<_, _>>();
        let mut entries = Vec::new();
        let mut omitted = 0;
        for mut record in self.activities().map_err(|e| e.to_string())? {
            if awards.contains(&record.id) {
                omitted += 1;
                continue;
            }
            let category = record
                .category_id
                .take()
                .and_then(|id| categories.get(&id).cloned());
            entries.push(ActivityEntry { record, category });
        }
        let pack = ActivityPack::new(entries, omitted);
        pack.validate()?;
        drop(stmt);
        tx.commit().map_err(sql)?;
        Ok(pack)
    }

    pub fn export_activities(&self) -> Result<Vec<u8>, String> {
        let pack = self.activity_pack()?;
        let bytes = serde_json::to_vec_pretty(&pack).map_err(|e| e.to_string())?;
        if bytes.len() > MAX_TRANSFER_BYTES {
            return Err("Activity export exceeds 8 MiB. Use workspace backup instead.".into());
        }
        Ok(bytes)
    }

    pub fn export_activities_csv(&self) -> Result<Vec<u8>, String> {
        let pack = self.activity_pack()?;
        if serde_json::to_vec(&pack).map_err(|e| e.to_string())?.len() > MAX_TRANSFER_BYTES {
            return Err(
                "Decoded activity data exceeds 8 MiB. Use workspace backup instead.".into(),
            );
        }
        encode_csv(&pack)
    }

    pub fn import_activities(
        &self,
        pack: &ActivityPack,
        preview: bool,
    ) -> Result<ImportResult, String> {
        pack.validate()?;
        let tx = self.connection.unchecked_transaction().map_err(sql)?;
        let mut result = ImportResult {
            inserted: 0,
            unchanged: 0,
            new_categories: 0,
        };
        for (index, entry) in pack.entries.iter().enumerate() {
            let mut r = entry.record.clone();
            if r.id.is_empty() {
                let bytes = serde_json::to_vec(entry).map_err(|e| e.to_string())?;
                r.id = format!("import-{}", hex::encode(Sha256::digest(bytes)));
            }
            if let Some(name) = &entry.category {
                r.category_id =
                    Some(match crate::records::category_id(&tx, name).map_err(sql)? {
                        Some(id) => id,
                        None => {
                            let id = self.create_category(name).map_err(|e| e.to_string())?.id;
                            result.new_categories += 1;
                            id
                        }
                    });
            }
            if let Some(existing) = self.activity(&r.id).map_err(|e| e.to_string())? {
                if existing != r {
                    return Err(format!(
                        "Row {}: activity ID conflicts with existing data.",
                        index + 1
                    ));
                }
                result.unchanged += 1;
                continue;
            }
            tx.execute("INSERT INTO activities(id,title,provider,kind,status,started_on,completed_on,hours_milli,official_credit_milli,official_credit_unit,claimed_credit_milli,claimed_credit_unit,category_id,related_certification_id,instructor,location,delivery_mode,reference,url,notes,evidence_required,archived) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22)",params![r.id,r.title,r.provider,r.kind,r.status,r.started_on,r.completed_on,r.hours_milli,r.official_credit_milli,r.official_credit_unit,r.claimed_credit_milli,r.claimed_credit_unit,r.category_id,r.related_certification_id,r.instructor,r.location,r.delivery_mode,r.reference,r.url,r.notes,r.evidence_required,r.archived]).map_err(|e|format!("Row {}: {e}",index+1))?;
            result.inserted += 1;
        }
        if preview {
            tx.rollback().map_err(sql)?;
        } else {
            tx.commit().map_err(sql)?;
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_repeat_and_roundtrip_preserve_zero_and_notes() {
        let root = tempfile::tempdir().unwrap();
        let ws = Workspace::open_default(root.path()).unwrap();
        let bytes=b"title,kind,status,hours_milli,notes,category\r\n\"Course, A\",course,completed,0,\"line 1\nline \"\"2\"\"\",Test\r\n";
        let pack = ActivityPack::from_bytes(bytes, true).unwrap();
        assert_eq!(ws.import_activities(&pack, true).unwrap().inserted, 1);
        assert!(ws.activities().unwrap().is_empty());
        assert!(ws.categories().unwrap().is_empty());
        assert_eq!(ws.import_activities(&pack, false).unwrap().inserted, 1);
        assert_eq!(ws.import_activities(&pack, false).unwrap().unchanged, 1);
        let exported = ws.export_activities().unwrap();
        let decoded = ActivityPack::from_bytes(&exported, false).unwrap();
        assert_eq!(decoded.entries[0].record.hours_milli, Some(0));
        assert_eq!(
            decoded.entries[0].record.notes.as_deref(),
            Some("line 1\nline \"2\"")
        );
        assert_eq!(ws.import_activities(&decoded, false).unwrap().unchanged, 1);
    }

    #[test]
    fn csv_export_roundtrip_preserves_fields_and_escapes_formula_text() {
        let root = tempfile::tempdir().unwrap();
        let ws = Workspace::open_default(root.path()).unwrap();
        let category = ws.create_category("+Learning").unwrap();
        let first = ws
            .create_activity_checked(ActivityRecord {
                title: "=Example, \"course\"".into(),
                provider: Some("'Provider".into()),
                kind: "course".into(),
                status: "completed".into(),
                completed_on: Some("2026-01-15".into()),
                hours_milli: Some(0),
                official_credit_milli: Some(0),
                official_credit_unit: Some("CPE".into()),
                claimed_credit_milli: Some(1250),
                claimed_credit_unit: Some("CPE".into()),
                category_id: Some(category.id),
                notes: Some("\t@value\r\nline \"2\"; zażółć".into()),
                reference: Some("  -001".into()),
                evidence_required: Some(false),
                archived: true,
                ..Default::default()
            })
            .unwrap();
        let second = ws
            .create_activity_checked(ActivityRecord {
                title: "Second".into(),
                kind: "course".into(),
                status: "unknown".into(),
                notes: Some(String::new()),
                ..Default::default()
            })
            .unwrap();
        let bytes = ws.export_activities_csv().unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        assert!(text.contains("\"'=Example, \"\"course\"\"\""));
        assert!(text.contains("\"''Provider\""));
        assert!(text.contains("\"'+Learning\""));
        assert!(text.contains("\"'\t@value"));
        assert!(text.contains("\"'  -001\""));
        let pack = ActivityPack::from_bytes(&bytes, true).unwrap();
        assert_eq!(pack.entries.len(), 2);
        assert_eq!(ws.import_activities(&pack, true).unwrap().unchanged, 2);
        let other = tempfile::tempdir().unwrap();
        let destination = Workspace::open_default(other.path()).unwrap();
        destination.create_category("Other").unwrap();
        assert_eq!(
            destination.import_activities(&pack, true).unwrap().inserted,
            2
        );
        assert!(destination.activities().unwrap().is_empty());
        assert_eq!(
            destination
                .import_activities(&pack, false)
                .unwrap()
                .inserted,
            2
        );
        let mut expected = first.clone();
        expected.category_id = Some(
            destination
                .categories()
                .unwrap()
                .into_iter()
                .find(|c| c.name == "+Learning")
                .unwrap()
                .id,
        );
        assert_eq!(destination.activity(&first.id).unwrap(), Some(expected));
        assert_eq!(destination.activity(&second.id).unwrap(), Some(second));
        assert_eq!(
            destination
                .import_activities(&pack, false)
                .unwrap()
                .unchanged,
            2
        );
        assert_eq!(destination.export_activities_csv().unwrap(), bytes);
    }

    #[test]
    fn ordinary_csv_retains_apostrophes_and_invalid_marker_is_rejected() {
        let pack = ActivityPack::from_bytes(
            b"title,kind,status,notes\n'Original,course,unknown,'note\n",
            true,
        )
        .unwrap();
        assert_eq!(pack.entries[0].record.title, "'Original");
        assert_eq!(pack.entries[0].record.notes.as_deref(), Some("'note"));
        assert!(ActivityPack::from_bytes(
            b"certtally_csv_v1,title,kind,status\n2,Course,course,unknown\n",
            true
        )
        .is_err());
        assert!(ActivityPack::from_bytes(
            b"certtally_csv_v1,title,kind,status\n,Course,course,unknown\n",
            true
        )
        .is_err());
        for value in [
            "=x",
            "+x",
            "-x",
            "@x",
            "  =x",
            "\ttext",
            "\rtext",
            "\ntext",
            "＝x",
            "\u{feff}=x",
            "'x",
            "",
        ] {
            assert_eq!(csv_text(value), format!("'{value}"));
        }
        assert_eq!(csv_text("Normal text"), "Normal text");
    }

    #[test]
    fn rejects_bad_csv_and_rolls_back_on_invalid_reference() {
        assert!(ActivityPack::from_bytes(b"title,kind,status\n\"bad", true).is_err());
        assert!(ActivityPack::from_bytes(b"title,title,kind,status\n", true).is_err());
        let root = tempfile::tempdir().unwrap();
        let ws = Workspace::open_default(root.path()).unwrap();
        let pack=ActivityPack::from_bytes(b"title,kind,status,related_certification_id,category\nOne,course,unknown,,New\nTwo,course,unknown,missing,New\n",true).unwrap();
        assert!(ws.import_activities(&pack, false).is_err());
        assert!(ws.activities().unwrap().is_empty());
        assert!(ws.categories().unwrap().is_empty());
    }
}
