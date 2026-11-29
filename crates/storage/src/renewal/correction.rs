use crate::Workspace;
use certtally_core::domain::{civil_date, DateRange};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorrectionInput {
    pub previous_starts_on: String,
    pub previous_ends_on: String,
    pub starts_on: String,
    pub ends_on: String,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct CorrectionRecord {
    pub sequence: i64,
    pub previous_starts_on: String,
    pub previous_ends_on: String,
    pub starts_on: String,
    pub ends_on: String,
    pub reason: String,
    pub recorded_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoidInput {
    pub previous_starts_on: String,
    pub previous_ends_on: String,
    pub previous_status: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct VoidRecord {
    pub reason: String,
    pub recorded_at: String,
}

#[derive(Debug, Serialize)]
pub struct VoidResult {
    pub expiry: Option<String>,
}

struct RestoredCycle {
    id: String,
    expiry: Option<String>,
    original_ends_on: Option<String>,
}

fn checked_reason(value: &str) -> Result<&str, String> {
    let reason = value.trim();
    if reason.is_empty()
        || reason.chars().count() > 2000
        || reason
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err("Enter a reason of 1–2000 characters.".into());
    }
    Ok(reason)
}

pub(super) fn void_record(
    connection: &Connection,
    cycle_id: &str,
) -> Result<Option<VoidRecord>, String> {
    connection
        .query_row(
            "SELECT reason,recorded_at FROM cycle_voids WHERE cycle_id=?1",
            [cycle_id],
            |r| {
                Ok(VoidRecord {
                    reason: r.get(0)?,
                    recorded_at: r.get(1)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
}

fn previous_cycle(
    connection: &Connection,
    certification_id: &str,
    cycle_id: &str,
    starts_on: &str,
    ends_on: &str,
    expiry: Option<&str>,
) -> Result<RestoredCycle, String> {
    let origin: Option<(String, Option<String>, Option<i64>)> = connection.query_row(
        "SELECT previous_cycle_id,previous_expiry,shortening_sequence FROM cycle_renewal_origins WHERE cycle_id=?1",
        [cycle_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ).optional().map_err(|e| e.to_string())?;
    let recorded_id = origin.as_ref().map(|entry| entry.0.as_str());
    let candidate: Option<(String,String,String,String,bool)> = connection.query_row(
        "SELECT r.id,r.starts_on,r.ends_on,r.status,EXISTS(SELECT 1 FROM independent_credit_periods WHERE cycle_id=r.id)
         FROM renewal_cycles r WHERE r.certification_id=?1 AND r.status<>'superseded' AND r.starts_on<?2
         ORDER BY r.starts_on DESC LIMIT 1",
        params![certification_id, starts_on],
        |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)),
    ).optional().map_err(|e| e.to_string())?;
    let (id, prior_start, prior_end, _, independent) = candidate
        .filter(|(id, _, _, status, _)| {
            status == "renewed" && recorded_id.is_none_or(|recorded| id == recorded)
        })
        .ok_or(
            "Cannot identify the previous confirmed period. Review renewal history before voiding.",
        )?;
    let separate: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM independent_credit_periods WHERE cycle_id=?1)",
            [cycle_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let mut original_ends_on = None;
    let restored_expiry = if let Some((_, previous_expiry, sequence)) = origin {
        if !separate && expiry != Some(ends_on) {
            return Err(
                "The current credential expiry changed. Review renewal history before voiding."
                    .into(),
            );
        }
        if let Some(sequence) = sequence {
            original_ends_on = connection
                .query_row(
                    "SELECT previous_ends_on FROM cycle_corrections
                 WHERE sequence=?1 AND cycle_id=?2 AND starts_on=?3 AND ends_on=?4
                 AND sequence=(SELECT max(sequence) FROM cycle_corrections WHERE cycle_id=?2)",
                    params![sequence, id, prior_start, prior_end],
                    |r| r.get::<_, String>(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if original_ends_on.is_none() {
                return Err("The previous period was corrected after early renewal. Review its history before voiding.".into());
            }
        }
        if independent {
            if separate {
                expiry.map(str::to_owned)
            } else {
                previous_expiry
            }
        } else {
            let end = original_ends_on.as_deref().unwrap_or(&prior_end);
            if separate && expiry != Some(end) {
                return Err("Credential validity changed independently of these credit periods. Review the recorded dates before voiding.".into());
            }
            Some(end.to_owned())
        }
    } else {
        if expiry != Some(ends_on) {
            return Err("The previous credential expiry was not saved. Review renewal history before voiding.".into());
        }
        Some(prior_end)
    };
    Ok(RestoredCycle {
        id,
        expiry: restored_expiry,
        original_ends_on,
    })
}

impl Workspace {
    pub fn cycle_corrections(
        &self,
        certification_id: &str,
        cycle_id: &str,
    ) -> Result<Vec<CorrectionRecord>, String> {
        let exists: bool = self
            .connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM renewal_cycles WHERE id=?1 AND certification_id=?2)",
                params![cycle_id, certification_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !exists {
            return Err("Renewal cycle not found.".into());
        }
        let mut stmt = self.connection.prepare("SELECT sequence,previous_starts_on,previous_ends_on,starts_on,ends_on,reason,recorded_at FROM cycle_corrections WHERE cycle_id=?1 ORDER BY sequence DESC LIMIT 1000").map_err(|e|e.to_string())?;
        let rows = stmt
            .query_map([cycle_id], |r| {
                Ok(CorrectionRecord {
                    sequence: r.get(0)?,
                    previous_starts_on: r.get(1)?,
                    previous_ends_on: r.get(2)?,
                    starts_on: r.get(3)?,
                    ends_on: r.get(4)?,
                    reason: r.get(5)?,
                    recorded_at: r.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn correct_cycle_dates(
        &mut self,
        certification_id: &str,
        cycle_id: &str,
        input: &CorrectionInput,
    ) -> Result<Option<String>, String> {
        let start = civil_date(&input.starts_on).map_err(|e| e.to_string())?;
        let end = civil_date(&input.ends_on).map_err(|e| e.to_string())?;
        DateRange::new(start, end).map_err(|e| e.to_string())?;
        let reason = checked_reason(&input.reason)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let (old_start,old_end,status,issued,expiry): (String,String,String,Option<String>,Option<String>) = tx.query_row("SELECT r.starts_on,r.ends_on,r.status,c.issued_on,c.expires_on FROM renewal_cycles r JOIN certifications c ON c.id=r.certification_id WHERE r.id=?1 AND c.id=?2 AND c.kind='renewable' AND c.archived=0", params![cycle_id,certification_id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).map_err(|e|e.to_string())?;
        if old_start != input.previous_starts_on || old_end != input.previous_ends_on {
            return Err("Cycle changed since the form was opened. Refresh and retry.".into());
        }
        if old_start == input.starts_on && old_end == input.ends_on {
            return Err("No date change to record.".into());
        }
        if status == "superseded" || issued.as_ref().is_some_and(|date| date > &input.starts_on) {
            return Err("Invalid correction for this certification.".into());
        }
        let current = status == "recorded";
        let separate: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM independent_credit_periods WHERE cycle_id=?1)",
                [cycle_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if current {
            let conflict: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM renewal_cycles WHERE certification_id=?1 AND id<>?2 AND status<>'superseded' AND (status='recorded' OR ends_on>=?3))",params![certification_id,cycle_id,input.starts_on],|r|r.get(0)).map_err(|e|e.to_string())?;
            if conflict || (!separate && expiry.as_ref() != Some(&old_end)) {
                return Err("Current cycle history is inconsistent or would overlap. Review existing periods first.".into());
            }
        } else if !separate && expiry.as_ref().is_some_and(|date| date <= &input.ends_on) {
            return Err(
                "Historical cycle must end before the recorded certification expiry.".into(),
            );
        }
        let reordered: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM renewal_cycles WHERE certification_id=?1 AND id<>?2 AND status<>'superseded' AND ((starts_on<?3 AND starts_on>=?4) OR (starts_on>?3 AND starts_on<=?4)))", params![certification_id,cycle_id,old_start,input.starts_on], |r|r.get(0)).map_err(|e|e.to_string())?;
        if reordered {
            return Err("Correction would reorder historical cycles.".into());
        }
        let next_event_conflict: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM credential_events e JOIN renewal_cycles n ON n.id=e.renewal_cycle_id WHERE n.id=(SELECT id FROM renewal_cycles WHERE certification_id=?1 AND status<>'superseded' AND starts_on>?2 ORDER BY starts_on LIMIT 1) AND e.kind IN ('renewed','reinstated') AND e.occurred_on<?3)",params![certification_id,old_start,input.starts_on],|r|r.get(0)).map_err(|e|e.to_string())?;
        if next_event_conflict {
            return Err("Correction conflicts with the following renewal event.".into());
        }
        tx.execute("INSERT INTO cycle_corrections(cycle_id,previous_starts_on,previous_ends_on,starts_on,ends_on,reason) VALUES (?1,?2,?3,?4,?5,?6)",params![cycle_id,old_start,old_end,input.starts_on,input.ends_on,reason]).map_err(|e|e.to_string())?;
        tx.execute(
            "UPDATE renewal_cycles SET starts_on=?1,ends_on=?2 WHERE id=?3",
            params![input.starts_on, input.ends_on, cycle_id],
        )
        .map_err(|e| e.to_string())?;
        if current && !separate {
            tx.execute(
                "UPDATE certifications SET expires_on=?1 WHERE id=?2",
                params![input.ends_on, certification_id],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok((current && !separate).then(|| input.ends_on.clone()))
    }

    pub fn void_cycle(
        &mut self,
        certification_id: &str,
        cycle_id: &str,
        input: &VoidInput,
    ) -> Result<VoidResult, String> {
        let reason = checked_reason(&input.reason)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let (starts_on, ends_on, status, expiry): (String, String, String, Option<String>) = tx
            .query_row(
                "SELECT r.starts_on,r.ends_on,r.status,c.expires_on FROM renewal_cycles r
             JOIN certifications c ON c.id=r.certification_id
             WHERE r.id=?1 AND c.id=?2 AND c.kind='renewable' AND c.archived=0",
                params![cycle_id, certification_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .ok_or("Cycle not found for an active certification.")?;
        if (
            input.previous_starts_on.as_str(),
            input.previous_ends_on.as_str(),
            input.previous_status.as_str(),
        ) != (starts_on.as_str(), ends_on.as_str(), status.as_str())
        {
            return Err("Cycle changed since the form was opened. Refresh and retry.".into());
        }
        if !matches!(status.as_str(), "recorded" | "closed") {
            return Err("Only the latest recorded period or a manually recorded historical period can be voided.".into());
        }
        let open_fee: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM fee_obligations f WHERE f.cycle_id=?1 AND f.waived=0
             AND (f.amount_minor IS NULL OR f.amount_minor>coalesce((SELECT sum(p.amount_minor) FROM fee_payments p
                  WHERE p.fee_id=f.id AND p.paid_on<=date('now','localtime')),0)))",
            [cycle_id],
            |r|r.get(0),
        ).map_err(|e|e.to_string())?;
        if open_fee {
            return Err("Resolve or unlink open fees for this cycle before voiding it.".into());
        }
        let event_count: i64 = tx.query_row(
            "SELECT count(*) FROM credential_events WHERE renewal_cycle_id=?1 AND kind IN ('renewed','reinstated')",
            [cycle_id],
            |r|r.get(0),
        ).map_err(|e|e.to_string())?;
        let restored =
            match (status.as_str(), event_count) {
                ("recorded", 1) => Some(previous_cycle(
                    &tx,
                    certification_id,
                    cycle_id,
                    &starts_on,
                    &ends_on,
                    expiry.as_deref(),
                )?),
                (_, 0) => None,
                _ => return Err(
                    "Renewal history is inconsistent. Review the recorded events before voiding."
                        .into(),
                ),
            };
        let current_expiry = restored
            .as_ref()
            .map_or(expiry.as_deref(), |r| r.expiry.as_deref());
        tx.execute(
            "INSERT INTO cycle_voids(cycle_id,previous_status,restored_cycle_id,expiry_before,expiry_after,reason)
             VALUES (?1,?2,?3,?4,?5,?6)",
            params![cycle_id,status,restored.as_ref().map(|r|r.id.as_str()),expiry,current_expiry,reason],
        ).map_err(|e|e.to_string())?;
        tx.execute(
            "UPDATE renewal_cycles SET status='superseded' WHERE id=?1",
            [cycle_id],
        )
        .map_err(|e| e.to_string())?;
        if let Some(previous) = restored.as_ref() {
            if let Some(end) = previous.original_ends_on.as_deref() {
                tx.execute(
                    "INSERT INTO cycle_corrections(cycle_id,previous_starts_on,previous_ends_on,starts_on,ends_on,reason)
                     SELECT id,starts_on,ends_on,starts_on,?2,'Restored the original end date after voiding early renewal.'
                     FROM renewal_cycles WHERE id=?1",
                    params![previous.id,end],
                ).map_err(|e|e.to_string())?;
                tx.execute(
                    "UPDATE renewal_cycles SET ends_on=?1 WHERE id=?2",
                    params![end, previous.id],
                )
                .map_err(|e| e.to_string())?;
            }
            tx.execute(
                "UPDATE renewal_cycles SET status='recorded' WHERE id=?1",
                [&previous.id],
            )
            .map_err(|e| e.to_string())?;
            tx.execute(
                "UPDATE certifications SET expires_on=?1 WHERE id=?2",
                params![current_expiry, certification_id],
            )
            .map_err(|e| e.to_string())?;
        }
        let expiry = current_expiry.map(str::to_owned);
        tx.commit().map_err(|e| e.to_string())?;
        Ok(VoidResult { expiry })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(root: &std::path::Path) -> Workspace {
        let workspace = Workspace::open_default(root).unwrap();
        workspace.connection.execute_batch("INSERT INTO certifications(id,title,kind,issued_on,expires_on) VALUES('c','Synthetic','renewable','2022-01-01','2028-12-31'); INSERT INTO renewal_cycles(id,certification_id,starts_on,ends_on,status) VALUES('old','c','2022-01-01','2024-12-31','renewed'),('now','c','2025-01-01','2028-12-31','recorded');").unwrap();
        workspace
    }

    fn input(start: &str, end: &str) -> CorrectionInput {
        CorrectionInput {
            previous_starts_on: "2025-01-01".into(),
            previous_ends_on: "2028-12-31".into(),
            starts_on: start.into(),
            ends_on: end.into(),
            reason: "Correct issuer dates".into(),
        }
    }

    #[test]
    fn correction_updates_expiry_and_preserves_audit() {
        let root = tempfile::tempdir().unwrap();
        let mut workspace = setup(root.path());
        assert_eq!(
            workspace
                .correct_cycle_dates("c", "now", &input("2025-01-02", "2028-12-30"))
                .unwrap()
                .as_deref(),
            Some("2028-12-30")
        );
        let actual: String = workspace
            .connection
            .query_row(
                "SELECT expires_on FROM certifications WHERE id='c'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(actual, "2028-12-30");
        let history = workspace.cycle_corrections("c", "now").unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].previous_ends_on, "2028-12-31");
        assert!(workspace
            .correct_cycle_dates("c", "now", &input("2025-01-03", "2028-12-29"))
            .is_err());
        assert!(workspace
            .connection
            .execute("DELETE FROM cycle_corrections", [])
            .is_err());
        assert!(workspace.cycle_corrections("wrong", "now").is_err());
    }

    #[test]
    fn overlapping_or_excluding_linked_data_rolls_back() {
        let root = tempfile::tempdir().unwrap();
        let mut workspace = setup(root.path());
        assert!(workspace
            .correct_cycle_dates("c", "now", &input("2024-12-31", "2028-12-31"))
            .is_err());
        workspace.connection.execute("INSERT INTO cycle_renewal_routes(id,cycle_id,kind,source_title,occurred_on,status) VALUES('route','now','other','Synthetic route','2028-12-31','recorded')",[]).unwrap();
        assert!(workspace
            .correct_cycle_dates("c", "now", &input("2025-01-01", "2028-12-30"))
            .is_err());
        assert!(workspace.cycle_corrections("c", "now").unwrap().is_empty());
        let actual: String = workspace
            .connection
            .query_row(
                "SELECT expires_on FROM certifications WHERE id='c'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(actual, "2028-12-31");
    }
}
