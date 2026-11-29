mod advanced;
mod learning;
mod readiness;
pub use advanced::ReportFilters;

use crate::Workspace;
use certtally_core::domain::civil_date;
use rusqlite::{params, types::ValueRef, Connection, Params};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct ReportTable {
    pub name: &'static str,
    pub columns: Vec<&'static str>,
    pub rows: Vec<Vec<Option<String>>>,
}

#[derive(Debug, Serialize)]
pub struct ReportSnapshot {
    pub workspace: String,
    pub as_of: String,
    pub year: Option<u16>,
    pub tables: Vec<ReportTable>,
}

fn sql(error: rusqlite::Error) -> String {
    error.to_string()
}

fn decimal(value: i64, scale: u32) -> String {
    let divisor = 10_u64.pow(scale);
    let n = value.unsigned_abs();
    let sign = if value < 0 { "-" } else { "" };
    if scale == 0 || n.is_multiple_of(divisor) {
        return format!("{sign}{}", n / divisor);
    }
    let fraction = format!("{:0width$}", n % divisor, width = scale as usize);
    format!("{sign}{}.{}", n / divisor, fraction.trim_end_matches('0'))
}

fn table<P: Params>(
    connection: &Connection,
    name: &'static str,
    columns: &[(&'static str, u32)],
    query: &str,
    values: P,
) -> Result<ReportTable, String> {
    let mut statement = connection.prepare(query).map_err(sql)?;
    if statement.column_count() != columns.len() {
        return Err("Invalid report column definition.".into());
    }
    let rows = statement
        .query_map(values, |row| {
            columns
                .iter()
                .enumerate()
                .map(|(index, (_, scale))| match row.get_ref(index)? {
                    ValueRef::Null => Ok(None),
                    ValueRef::Integer(value) => Ok(Some(decimal(value, *scale))),
                    ValueRef::Text(value) => Ok(Some(String::from_utf8_lossy(value).into_owned())),
                    _ => Err(rusqlite::Error::InvalidQuery),
                })
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(sql)?;
    let mut result = Vec::new();
    for row in rows {
        if result.len() >= 50_000 {
            return Err("Report exceeds 50,000 rows per section. Select a smaller dataset.".into());
        }
        result.push(row.map_err(sql)?);
    }
    Ok(ReportTable {
        name,
        columns: columns.iter().map(|(name, _)| *name).collect(),
        rows: result,
    })
}

impl Workspace {
    pub fn report_snapshot(
        &self,
        as_of: &str,
        year: Option<u16>,
        overview_only: bool,
    ) -> Result<ReportSnapshot, String> {
        civil_date(as_of).map_err(|e| e.to_string())?;
        if year.is_some_and(|y| !(1..=9999).contains(&y)) {
            return Err("Invalid report year.".into());
        }
        let year_filter = year.map_or_else(String::new, |y| format!("{y:04}"));
        let tx = self.connection.unchecked_transaction().map_err(sql)?;
        let mut tables = vec![
        table(&tx,"Overview",&[("Metric",0),("Value",0)],
            "SELECT 'Active certifications',count(*) FROM certifications WHERE archived=0 AND (issued_on IS NULL OR issued_on<=?1) AND (kind='lifetime' OR expires_on>=?1)
             UNION ALL SELECT 'Expiring within 90 days',count(*) FROM certifications WHERE archived=0 AND expires_on BETWEEN ?1 AND date(?1,'+90 days')
             UNION ALL SELECT 'Expired certifications',count(*) FROM certifications WHERE archived=0 AND expires_on<?1
             UNION ALL SELECT 'Completed activities this year',count(*) FROM activities WHERE status='completed' AND completed_on<=?1 AND substr(completed_on,1,4)=substr(?1,1,4)
             UNION ALL SELECT 'Pending claims',count(*) FROM cpe_claims q JOIN renewal_cycles r ON r.id=q.cycle_id JOIN certifications c ON c.id=r.certification_id WHERE c.archived=0 AND r.status<>'superseded' AND ?1 BETWEEN r.starts_on AND r.ends_on AND q.status IN ('suggested','submitted') AND q.completed_on<=?1
             UNION ALL SELECT 'Required evidence missing',count(*) FROM activities a WHERE a.archived=0 AND a.status='completed' AND a.completed_on<=?1 AND a.evidence_required=1 AND NOT EXISTS(SELECT 1 FROM evidence_files e WHERE e.activity_id=a.id AND e.evidence_type<>'payment')
             UNION ALL SELECT 'Fees overdue or due within 30 days',count(*) FROM fee_obligations f WHERE f.waived=0 AND f.due_on<=date(?1,'+30 days') AND (f.amount_minor IS NULL OR f.amount_minor>coalesce((SELECT sum(p.amount_minor) FROM fee_payments p WHERE p.fee_id=f.id AND p.paid_on<=?1),0))",[as_of])?,
        table(&tx,"Current renewal progress",&[("Certification",0),("Expires",0),("Unit",0),("Accepted",3),("Target",3),("Suggested",3),("Submitted",3)],
            "SELECT c.title,c.expires_on,p.credit_unit,
             CASE WHEN p.credit_unit IS NOT NULL THEN coalesce(sum(CASE WHEN q.status='accepted' THEN q.amount_milli ELSE 0 END),0) END,p.cycle_minimum_milli,
             CASE WHEN p.credit_unit IS NOT NULL THEN coalesce(sum(CASE WHEN q.status='suggested' THEN q.amount_milli ELSE 0 END),0) END,
             CASE WHEN p.credit_unit IS NOT NULL THEN coalesce(sum(CASE WHEN q.status='submitted' THEN q.amount_milli ELSE 0 END),0) END
             FROM certifications c LEFT JOIN renewal_cycles r ON r.certification_id=c.id AND r.status<>'superseded' AND ?1 BETWEEN r.starts_on AND r.ends_on
             LEFT JOIN program_versions p ON p.id=r.program_version_id LEFT JOIN cpe_claims q ON q.cycle_id=r.id AND q.completed_on<=?1
             WHERE c.archived=0 AND c.kind='renewable' GROUP BY c.id,r.id ORDER BY c.expires_on IS NULL,c.expires_on,c.title",[as_of])?,
        table(&tx,"Learning hours this year",&[("Completed activities",0),("Known hours",3),("Missing duration",0)],
            "SELECT count(*),sum(hours_milli),count(*)-count(hours_milli) FROM activities WHERE status='completed' AND completed_on<=?1 AND substr(completed_on,1,4)=substr(?1,1,4)",[as_of])?,
        table(&tx,"Fees needing attention",&[("Fee",0),("Due",0),("Currency",0),("Required (minor units)",0),("Paid (minor units)",0),("Decimal places",0)],
            "SELECT f.title,f.due_on,f.currency,f.amount_minor,coalesce(sum(p.amount_minor),0),f.exponent FROM fee_obligations f LEFT JOIN fee_payments p ON p.fee_id=f.id AND p.paid_on<=?1 WHERE f.waived=0 AND f.due_on<=date(?1,'+30 days') GROUP BY f.id HAVING f.amount_minor IS NULL OR f.amount_minor>coalesce(sum(p.amount_minor),0) ORDER BY f.due_on,f.title",[as_of])?,
        ];
        if !overview_only {
            tables.push(table(&tx,"Certifications",&[("ID",0),("Certification",0),("Provider",0),("Kind",0),("Issued",0),("Expires",0),("Category",0),("Archived",0)],
                "SELECT c.id,c.title,c.provider,c.kind,c.issued_on,c.expires_on,g.name,CASE WHEN c.archived=1 THEN 'Yes' ELSE 'No' END FROM certifications c LEFT JOIN categories g ON g.id=c.category_id ORDER BY c.title,c.id",[])?);
            tables.push(table(&tx,"Renewal cycles",&[("Cycle ID",0),("Certification",0),("Start",0),("End",0),("Status",0),("Unit",0),("Target",3),("Annual target",3),("Annual period",0),("Rule revision",0),("Void reason",0),("Voided at (UTC)",0)],
                "SELECT r.id,c.title,r.starts_on,r.ends_on,r.status,p.credit_unit,p.cycle_minimum_milli,p.annual_minimum_milli,p.annual_period,p.revision,v.reason,v.recorded_at FROM renewal_cycles r JOIN certifications c ON c.id=r.certification_id LEFT JOIN program_versions p ON p.id=r.program_version_id LEFT JOIN cycle_voids v ON v.cycle_id=r.id ORDER BY r.starts_on DESC,c.title,r.id",[])?);
            tables.push(table(&tx,"Activities",&[("ID",0),("Activity",0),("Provider",0),("Type",0),("Status",0),("Completed",0),("Hours",3),("Official credits",3),("Official unit",0),("Declared credits",3),("Declared unit",0),("Category",0),("Archived",0)],
                "SELECT a.id,a.title,a.provider,a.kind,a.status,a.completed_on,a.hours_milli,a.official_credit_milli,a.official_credit_unit,a.claimed_credit_milli,a.claimed_credit_unit,g.name,CASE WHEN a.archived=1 THEN 'Yes' ELSE 'No' END FROM activities a LEFT JOIN categories g ON g.id=a.category_id WHERE ?1='' OR substr(a.completed_on,1,4)=?1 ORDER BY a.completed_on DESC,a.title,a.id",[&year_filter])?);
            tables.push(table(&tx,"Learning by year",&[("Year",0),("Activities",0),("Known hours",3),("Missing duration",0)],
                "SELECT substr(completed_on,1,4),count(*),sum(hours_milli),count(*)-count(hours_milli) FROM activities WHERE status='completed' AND completed_on<=?1 AND (?2='' OR substr(completed_on,1,4)=?2) GROUP BY substr(completed_on,1,4) ORDER BY 1 DESC",params![as_of,year_filter])?);
            tables.push(table(&tx,"Learning by category",&[("Category",0),("Activities",0),("Known hours",3)],
                "SELECT coalesce(g.name,'Uncategorized'),count(*),sum(a.hours_milli) FROM activities a LEFT JOIN categories g ON g.id=a.category_id WHERE a.status='completed' AND a.completed_on<=?1 AND (?2='' OR substr(a.completed_on,1,4)=?2) GROUP BY g.id ORDER BY 1",params![as_of,year_filter])?);
            tables.push(table(&tx,"Learning credits by unit",&[("Unit",0),("Activities",0),("Official credits",3)],
                "SELECT official_credit_unit,count(*),sum(official_credit_milli) FROM activities WHERE status='completed' AND completed_on<=?1 AND official_credit_milli IS NOT NULL AND official_credit_unit IS NOT NULL AND (?2='' OR substr(completed_on,1,4)=?2) GROUP BY official_credit_unit ORDER BY 1",params![as_of,year_filter])?);
            tables.push(table(&tx,"CPE claims",&[("Claim ID",0),("Cycle ID",0),("Certification",0),("Activity",0),("Completed",0),("Points",3),("Unit",0),("Status",0),("Issuer category",0),("Cycle status",0)],
                "SELECT q.id,q.cycle_id,c.title,q.activity_title,q.completed_on,q.amount_milli,q.unit,q.status,cap.label,r.status FROM cpe_claims q JOIN renewal_cycles r ON r.id=q.cycle_id JOIN certifications c ON c.id=r.certification_id LEFT JOIN claim_category_assignments a ON a.claim_id=q.id LEFT JOIN cycle_category_caps cap ON cap.id=a.cap_id WHERE ?1='' OR substr(q.completed_on,1,4)=?1 ORDER BY q.completed_on DESC,q.id",[&year_filter])?);
            tables.push(table(&tx,"Fees",&[("Fee ID",0),("Fee",0),("Due",0),("Currency",0),("Required (minor units)",0),("Paid (minor units)",0),("Decimal places",0),("Waived",0)],
                "SELECT f.id,f.title,f.due_on,f.currency,f.amount_minor,coalesce(sum(p.amount_minor),0),f.exponent,CASE WHEN f.waived=1 THEN 'Yes' ELSE 'No' END FROM fee_obligations f LEFT JOIN fee_payments p ON p.fee_id=f.id AND p.paid_on<=?1 GROUP BY f.id ORDER BY f.due_on IS NULL,f.due_on,f.id",[as_of])?);
            tables.push(table(&tx,"Payments",&[("Payment ID",0),("Fee",0),("Paid on",0),("Currency",0),("Amount (minor units)",0),("Decimal places",0)],
                "SELECT p.id,f.title,p.paid_on,f.currency,p.amount_minor,f.exponent FROM fee_payments p JOIN fee_obligations f ON f.id=p.fee_id WHERE ?1='' OR substr(p.paid_on,1,4)=?1 ORDER BY p.paid_on DESC,p.id",[&year_filter])?);
            tables.push(table(&tx,"Evidence inventory",&[("ID",0),("Owner",0),("Label",0),("Type",0),("Bytes",0),("SHA-256",0)],
                "SELECT e.id,coalesce(c.title,a.title,f.title),e.label,e.evidence_type,e.size_bytes,e.sha256 FROM evidence_files e LEFT JOIN certifications c ON c.id=e.certification_id LEFT JOIN activities a ON a.id=e.activity_id LEFT JOIN fee_obligations f ON f.id=e.fee_id ORDER BY 2,e.id",[])?);
            tables.push(table(&tx,"Timeline",&[("Date",0),("Event",0),("Record",0)],
                "SELECT e.occurred_on,CASE WHEN r.status='superseded' THEN 'voided '||e.kind ELSE e.kind END,coalesce(c.title,a.title)
                 FROM credential_events e LEFT JOIN certifications c ON c.id=e.certification_id LEFT JOIN activities a ON a.id=e.activity_id
                 LEFT JOIN renewal_cycles r ON r.id=e.renewal_cycle_id WHERE ?1='' OR substr(occurred_on,1,4)=?1
                 UNION ALL SELECT substr(v.recorded_at,1,10),'renewal cycle voided',c.title FROM cycle_voids v JOIN renewal_cycles r ON r.id=v.cycle_id
                 JOIN certifications c ON c.id=r.certification_id WHERE ?1='' OR substr(v.recorded_at,1,4)=?1
                 UNION ALL SELECT completed_on,'activity completed',title FROM activities WHERE status='completed' AND completed_on IS NOT NULL AND (?1='' OR substr(completed_on,1,4)=?1) UNION ALL SELECT paid_on,'fee payment',f.title FROM fee_payments p JOIN fee_obligations f ON f.id=p.fee_id WHERE ?1='' OR substr(paid_on,1,4)=?1 ORDER BY 1 DESC,2,3",[&year_filter])?);
            tables.push(table(&tx,"Claim audit history",&[("Sequence",0),("Recorded at (UTC)",0),("Cycle ID",0),("Claim ID",0),("Activity",0),("Completed",0),("Points",3),("Unit",0),("Action",0),("Previous status",0),("Status",0),("Previous points",3),("Reason",0)],
                "SELECT sequence,recorded_at,cycle_id,claim_id,activity_title,completed_on,amount_milli,unit,action,previous_status,status,previous_amount_milli,reason FROM claim_history WHERE ?1='' OR substr(completed_on,1,4)=?1 ORDER BY sequence DESC",[&year_filter])?);
            tables.push(table(&tx,"Alternative renewal routes",&[("Cycle ID",0),("Certification",0),("Route",0),("Source",0),("Date",0),("Status",0),("Cycle status",0)],
                "SELECT q.cycle_id,c.title,q.kind,q.source_title,q.occurred_on,q.status,r.status FROM cycle_renewal_routes q JOIN renewal_cycles r ON r.id=q.cycle_id JOIN certifications c ON c.id=r.certification_id WHERE ?1='' OR substr(q.occurred_on,1,4)=?1 ORDER BY q.occurred_on DESC,q.id",[&year_filter])?);
        }
        if !overview_only {
            advanced::append_advanced(self, &tx, &mut tables, as_of, &year_filter)?;
        }
        learning::append_learning(&tx, &mut tables, as_of, &year_filter, overview_only)?;
        tables.push(readiness::readiness_table(self, &tx, as_of)?);
        let workspace = self.name().map_err(|e| e.to_string())?;
        tx.commit().map_err(sql)?;
        Ok(ReportSnapshot {
            workspace,
            as_of: as_of.to_owned(),
            year,
            tables,
        })
    }
}

fn markdown(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\\', "&#92;")
        .replace('|', "&#124;")
        .replace('`', "&#96;")
        .replace('[', "&#91;")
        .replace(']', "&#93;")
        .replace('*', "&#42;")
        .replace('_', "&#95;")
        .replace(['\n', '\r'], " ")
}

fn csv(value: &str) -> String {
    let dangerous = value.trim_start().starts_with(['=', '+', '-', '@'])
        || value.starts_with(['\t', '\r', '\n']);
    let prefix = if dangerous { "'" } else { "" };
    format!("\"{prefix}{}\"", value.replace('"', "\"\""))
}

impl ReportSnapshot {
    pub fn export(
        &self,
        format: &str,
        section: Option<&str>,
        search: &str,
    ) -> Result<Vec<u8>, String> {
        if search.chars().count() > 200 {
            return Err("Search exceeds 200 characters.".into());
        }
        let needle = search.to_lowercase();
        let selected = self
            .tables
            .iter()
            .filter(|t| section.is_none_or(|s| t.name == s))
            .map(|t| ReportTable {
                name: t.name,
                columns: t.columns.clone(),
                rows: t
                    .rows
                    .iter()
                    .filter(|row| {
                        row.iter()
                            .flatten()
                            .any(|value| value.to_lowercase().contains(&needle))
                            || needle.is_empty()
                    })
                    .cloned()
                    .collect(),
            })
            .collect::<Vec<_>>();
        if selected.is_empty() {
            return Err("Unknown report section.".into());
        }
        let filtered = Self {
            workspace: self.workspace.clone(),
            as_of: self.as_of.clone(),
            year: self.year,
            tables: selected,
        };
        match format {
            "json" => serde_json::to_vec_pretty(&filtered).map_err(|e| e.to_string()),
            "csv" => {
                if filtered.tables.len() != 1 {
                    return Err("Choose one section for CSV export.".into());
                }
                let t = &filtered.tables[0];
                let mut out = t
                    .columns
                    .iter()
                    .map(|v| csv(v))
                    .collect::<Vec<_>>()
                    .join(",");
                out.push_str("\r\n");
                for row in &t.rows {
                    out.push_str(
                        &row.iter()
                            .map(|v| csv(v.as_deref().unwrap_or("")))
                            .collect::<Vec<_>>()
                            .join(","),
                    );
                    out.push_str("\r\n");
                }
                Ok(out.into_bytes())
            }
            "md" => {
                let mut out=format!("# CertTally report\n\nWorkspace: {}\n\nAs of: {} · Year filter: {}\n\nRecorded data, not issuer confirmation. Fees are in minor units; unknown values are marked —.\n\n",markdown(&filtered.workspace),filtered.as_of,filtered.year.map_or_else(||"All".to_owned(),|y|y.to_string()));
                for t in &filtered.tables {
                    out.push_str(&format!("## {}\n\n", t.name));
                    out.push_str(&format!(
                        "| {} |\n| {} |\n",
                        t.columns.join(" | "),
                        vec!["---"; t.columns.len()].join(" | ")
                    ));
                    for row in &t.rows {
                        out.push_str(&format!(
                            "| {} |\n",
                            row.iter()
                                .map(|v| markdown(v.as_deref().unwrap_or("—")))
                                .collect::<Vec<_>>()
                                .join(" | ")
                        ));
                    }
                    out.push('\n');
                }
                Ok(out.into_bytes())
            }
            _ => Err("Unsupported report format.".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting_is_exact_and_export_is_safe() {
        assert_eq!(decimal(9007199254740991, 3), "9007199254740.991");
        assert_eq!(decimal(-1250, 3), "-1.25");
        assert_eq!(csv("  =1+1"), "\"'  =1+1\"");
        assert_eq!(csv("a\"b"), "\"a\"\"b\"");
        assert!(!markdown("<script>|[x](y)").contains('<'));
    }

    #[test]
    fn report_empty_workspace_and_invalid_filters() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        let report = workspace
            .report_snapshot("2026-11-26", None, false)
            .unwrap();
        assert_eq!(report.tables[0].rows[0][1].as_deref(), Some("0"));
        assert!(report.export("csv", None, "").is_err());
        assert!(report.export("json", Some("unknown"), "").is_err());
        assert!(workspace
            .report_snapshot("2026-02-30", None, false)
            .is_err());
        assert!(workspace
            .report_snapshot("2026-11-26", Some(0), false)
            .is_err());
        assert!(report.export("md", None, "").is_ok());
    }
}
