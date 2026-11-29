use super::{decimal, sql, table, ReportSnapshot, ReportTable};
use crate::Workspace;
use certtally_core::domain::civil_date;
use rusqlite::{params, Connection};
use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReportFilters {
    pub provider: String,
    pub certification: String,
    pub status: String,
    pub from: String,
    pub to: String,
}

impl Workspace {
    pub fn filtered_report(
        &self,
        as_of: &str,
        year: Option<u16>,
        filters: &ReportFilters,
    ) -> Result<ReportSnapshot, String> {
        if [
            &filters.provider,
            &filters.certification,
            &filters.status,
            &filters.from,
            &filters.to,
        ]
        .iter()
        .all(|s| s.trim().is_empty())
        {
            return self.report_snapshot(as_of, year, false);
        }
        let mut validation = ReportSnapshot {
            workspace: String::new(),
            as_of: as_of.into(),
            year,
            tables: vec![],
        };
        validation.filter_records(filters)?;
        let connection = Connection::open_with_flags(
            self.database_path(),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .map_err(sql)?;
        connection
            .pragma_update(None, "trusted_schema", false)
            .map_err(sql)?;
        crate::records::register_text_fold(&connection).map_err(sql)?;
        connection.execute_batch("CREATE TEMP TABLE report_filter(provider TEXT,cert TEXT,status TEXT,lo TEXT,hi TEXT)").map_err(sql)?;
        connection
            .execute(
                "INSERT INTO report_filter VALUES(text_fold(?1),text_fold(?2),text_fold(?3),?4,?5)",
                params![
                    filters.provider.trim(),
                    filters.certification.trim(),
                    filters.status.trim(),
                    filters.from.trim(),
                    filters.to.trim()
                ],
            )
            .map_err(sql)?;
        connection
            .execute_batch(include_str!("filtered.sql"))
            .map_err(sql)?;
        let scoped = Workspace {
            directory: self.directory.clone(),
            connection,
        };
        let mut snapshot = scoped.report_snapshot(as_of, year, false)?;
        let mut relational = Vec::new();
        snapshot.tables.retain_mut(|table| {
            let covered = matches!(
                table.name,
                "Activities"
                    | "Learning by year"
                    | "Learning by category"
                    | "Learning credits by unit"
                    | "Learning by month"
                    | "Learning by type"
                    | "Declared learning credits by unit"
                    | "Learning hours this year"
            ) || (filters.status.trim().is_empty()
                && matches!(table.name, "Payments" | "Spending by year and currency"));
            if covered {
                relational.push(ReportTable {
                    name: table.name,
                    columns: table.columns.clone(),
                    rows: std::mem::take(&mut table.rows),
                });
            }
            !covered
        });
        snapshot.filter_records(filters)?;
        snapshot.tables.extend(relational);
        Ok(snapshot)
    }
}

impl ReportSnapshot {
    pub fn filter_records(&mut self, filters: &ReportFilters) -> Result<(), String> {
        let fields = [
            ("Provider", filters.provider.trim()),
            ("Certification", filters.certification.trim()),
            ("Status", filters.status.trim()),
        ];
        for (_, value) in fields {
            if value.chars().count() > 200 || value.chars().any(char::is_control) {
                return Err("Invalid report filter.".into());
            }
        }
        let from = filters.from.trim();
        let to = filters.to.trim();
        for date in [from, to].into_iter().filter(|v| !v.is_empty()) {
            civil_date(date).map_err(|e| e.to_string())?;
        }
        if !from.is_empty() && !to.is_empty() && from > to {
            return Err("Start date must not follow end date.".into());
        }
        if fields.iter().all(|(_, v)| v.is_empty()) && from.is_empty() && to.is_empty() {
            return Ok(());
        }
        let fields = fields.map(|(column, value)| (column, value.to_lowercase()));
        self.tables.retain_mut(|table| {
            let date_column = match table.name {
                "Certifications" => Some("Issued"),
                "Renewal cycles" | "Annual requirements" => Some("Start"),
                "Activities" | "CPE claims" | "Claim audit history" => Some("Completed"),
                "Fees" | "Fees needing attention" => Some("Due"),
                "Payments" => Some("Paid on"),
                "Timeline" | "Alternative renewal routes" => Some("Date"),
                _ => None,
            };
            if matches!(
                table.name,
                "Current renewal progress" | "Overview" | "Fees needing attention"
            ) {
                return false;
            }
            let mut predicates = Vec::new();
            for (column, needle) in &fields {
                if needle.is_empty() {
                    continue;
                }
                let Some(index) = table.columns.iter().position(|v| v == column) else {
                    return false;
                };
                predicates.push((index, needle));
            }
            let date_index = if !from.is_empty() || !to.is_empty() {
                let Some(index) =
                    date_column.and_then(|column| table.columns.iter().position(|v| *v == column))
                else {
                    return false;
                };
                Some(index)
            } else {
                None
            };
            table.rows.retain(|row| {
                predicates.iter().all(|(i, needle)| {
                    row[*i]
                        .as_deref()
                        .is_some_and(|v| v.to_lowercase().contains(needle.as_str()))
                }) && date_index.is_none_or(|i| {
                    row[i].as_deref().is_some_and(|v| {
                        !v.is_empty()
                            && (from.is_empty() || v >= from)
                            && (to.is_empty() || v <= to)
                    })
                })
            });
            true
        });
        Ok(())
    }
}

pub(super) fn append_advanced(
    workspace: &Workspace,
    connection: &Connection,
    tables: &mut Vec<ReportTable>,
    as_of: &str,
    year: &str,
) -> Result<(), String> {
    let mut spending = table(connection, "Spending by year and currency", &[("Year",0),("Currency",0),("Decimal places",0),("Paid",0),("Payments",0)],
        "SELECT substr(p.paid_on,1,4),f.currency,f.exponent,sum(p.amount_minor),count(*) FROM fee_payments p JOIN fee_obligations f ON f.id=p.fee_id WHERE p.paid_on<=?1 AND (?2='' OR substr(p.paid_on,1,4)=?2) GROUP BY 1,2,3 ORDER BY 1 DESC,2,3", params![as_of,year])?;
    for row in &mut spending.rows {
        let scale = row[2]
            .as_deref()
            .ok_or("Missing currency precision.")?
            .parse::<u32>()
            .map_err(|e| e.to_string())?;
        if scale > 4 {
            return Err("Invalid currency precision.".into());
        }
        let minor = row[3]
            .as_deref()
            .ok_or("Missing spending total.")?
            .parse::<i64>()
            .map_err(|e| e.to_string())?;
        row[3] = Some(decimal(minor, scale));
    }
    tables.push(spending);
    let mut annual = ReportTable {
        name: "Annual requirements",
        columns: vec![
            "Certification",
            "Cycle ID",
            "Start",
            "End",
            "Unit",
            "Accepted",
            "Target",
            "Status",
        ],
        rows: Vec::new(),
    };
    let mut caps = ReportTable {
        name: "Issuer category limits",
        columns: vec![
            "Certification",
            "Cycle ID",
            "Category",
            "Unit",
            "Accepted",
            "Limit",
            "Excess",
        ],
        rows: Vec::new(),
    };
    let mut statement = connection.prepare("SELECT c.id,c.title,r.id,p.credit_unit FROM renewal_cycles r JOIN certifications c ON c.id=r.certification_id LEFT JOIN program_versions p ON p.id=r.program_version_id WHERE r.status<>'superseded' ORDER BY c.title,r.starts_on,r.id LIMIT 5001").map_err(sql)?;
    let cycles = statement
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql)?;
    if cycles.len() > 5000 {
        return Err("Too many renewal cycles for a consolidated report.".into());
    }
    for (cert, title, cycle, unit) in cycles {
        let report = workspace.requirements_report(&cert, &cycle, as_of)?;
        if let Some(review) = report.annual.review {
            annual.rows.push(vec![
                Some(title.clone()),
                Some(cycle.clone()),
                None,
                None,
                unit.clone(),
                None,
                None,
                Some(review.into()),
            ]);
        }
        if annual.rows.len() > 50_000 {
            return Err("Annual report exceeds 50,000 rows.".into());
        }
        for window in report.annual.windows {
            annual.rows.push(vec![
                Some(title.clone()),
                Some(cycle.clone()),
                Some(window.starts_on),
                Some(window.ends_on),
                unit.clone(),
                Some(decimal(window.accepted_milli, 3)),
                Some(decimal(window.target_milli, 3)),
                Some(window.status.into()),
            ]);
            if annual.rows.len() > 50_000 {
                return Err("Annual report exceeds 50,000 rows.".into());
            }
        }
        for cap in report.caps {
            caps.rows.push(vec![
                Some(title.clone()),
                Some(cycle.clone()),
                Some(cap.label),
                unit.clone(),
                Some(decimal(cap.accepted_milli, 3)),
                if cap.maximum_milli == 9_007_199_254_740_991 {
                    None
                } else {
                    Some(decimal(cap.maximum_milli, 3))
                },
                Some(decimal(cap.excess_milli, 3)),
            ]);
            if caps.rows.len() > 50_000 {
                return Err("Category report exceeds 50,000 rows.".into());
            }
        }
    }
    tables.push(annual);
    tables.push(caps);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_hide_unrelated_sections_and_exclude_missing_dates() {
        let mut snapshot = ReportSnapshot {
            workspace: "Test".into(),
            as_of: "2026-01-01".into(),
            year: None,
            tables: vec![
                ReportTable {
                    name: "Activities",
                    columns: vec!["Provider", "Completed", "Status"],
                    rows: vec![
                        vec![
                            Some("Example".into()),
                            Some("2025-01-01".into()),
                            Some("completed".into()),
                        ],
                        vec![Some("Example".into()), None, Some("completed".into())],
                    ],
                },
                ReportTable {
                    name: "Overview",
                    columns: vec!["Metric"],
                    rows: vec![],
                },
            ],
        };
        snapshot
            .filter_records(&ReportFilters {
                provider: "EXAMPLE".into(),
                from: "2025-01-01".into(),
                to: "2025-12-31".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(snapshot.tables.len(), 1);
        assert_eq!(snapshot.tables[0].rows.len(), 1);
        assert!(snapshot
            .filter_records(&ReportFilters {
                from: "2025-02-30".into(),
                ..Default::default()
            })
            .is_err());
    }
}
