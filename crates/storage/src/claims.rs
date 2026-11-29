use crate::Workspace;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MAX_SAFE: i64 = 9_007_199_254_740_991;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimStatus {
    Suggested,
    Submitted,
    Accepted,
    Rejected,
    Excluded,
}

impl ClaimStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Suggested => "suggested",
            Self::Submitted => "submitted",
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
            Self::Excluded => "excluded",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Claim {
    pub id: String,
    pub activity_id: String,
    pub activity_title: String,
    pub changed_source: Option<String>,
    pub completed_on: String,
    pub amount_milli: i64,
    pub unit: String,
    pub status: String,
}

#[derive(Debug, Default, Serialize)]
pub struct ClaimTotals {
    pub suggested: i64,
    pub submitted: i64,
    pub accepted: i64,
    pub rejected: i64,
    pub excluded: i64,
}

impl ClaimTotals {
    fn add(&mut self, claim: &Claim) -> Result<(), String> {
        let total = match claim.status.as_str() {
            "suggested" => &mut self.suggested,
            "submitted" => &mut self.submitted,
            "accepted" => &mut self.accepted,
            "rejected" => &mut self.rejected,
            "excluded" => &mut self.excluded,
            _ => return Err("Invalid claim status.".into()),
        };
        *total = total
            .checked_add(claim.amount_milli)
            .filter(|n| *n <= MAX_SAFE)
            .ok_or("Credit total exceeds supported precision.")?;
        Ok(())
    }
}

#[derive(Debug, Serialize)]
pub struct ClaimLedger {
    pub claims: Vec<Claim>,
    pub totals: ClaimTotals,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClaimChange {
    Create {
        activity_id: String,
        amount_milli: i64,
        status: ClaimStatus,
    },
    ReviewSource {
        claim_id: String,
        expected_source: String,
    },
    Correct {
        claim_id: String,
        previous_amount_milli: i64,
        previous_status: ClaimStatus,
        amount_milli: i64,
        status: ClaimStatus,
        reason: String,
    },
}

pub(crate) fn require_writable_cycle(
    tx: &rusqlite::Connection,
    certification_id: &str,
    cycle_id: &str,
) -> Result<(), String> {
    let writable: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM renewal_cycles r JOIN certifications c ON c.id=r.certification_id WHERE r.id=?1 AND r.certification_id=?2 AND r.status<>'superseded' AND c.archived=0)", params![cycle_id,certification_id], |r| r.get(0)).map_err(|e| e.to_string())?;
    if !writable {
        return Err("This renewal cycle is read-only.".into());
    }
    Ok(())
}

fn unique_cycle_credit(
    tx: &rusqlite::Connection,
    certification_id: &str,
    cycle_id: &str,
    activity_id: &str,
    status: ClaimStatus,
) -> Result<(), String> {
    if matches!(status, ClaimStatus::Submitted | ClaimStatus::Accepted) {
        let used: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM cpe_claims q JOIN renewal_cycles r ON r.id=q.cycle_id WHERE r.certification_id=?1 AND r.status<>'superseded' AND q.cycle_id<>?2 AND q.activity_id=?3 AND q.status IN ('submitted','accepted'))", params![certification_id,cycle_id,activity_id],|r|r.get(0)).map_err(|e|e.to_string())?;
        if used {
            return Err("These credits are already submitted or accepted in another cycle of this certification.".into());
        }
    }
    Ok(())
}

impl Workspace {
    pub fn claim_ledger(
        &self,
        certification_id: &str,
        cycle_id: &str,
    ) -> Result<ClaimLedger, String> {
        let belongs: bool = self
            .connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM renewal_cycles WHERE id=?1 AND certification_id=?2)",
                params![cycle_id, certification_id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !belongs {
            return Err("Renewal cycle not found for this certification.".into());
        }
        let mut stmt = self.connection.prepare("SELECT q.id,q.activity_id,q.activity_title,q.completed_on,q.amount_milli,q.unit,q.status,CASE WHEN a.basis IS NOT (SELECT basis FROM claim_source_reviews WHERE claim_id=q.id ORDER BY sequence DESC LIMIT 1) THEN a.basis END FROM cpe_claims q JOIN activity_credit_basis a ON a.id=q.activity_id WHERE q.cycle_id=?1 ORDER BY q.completed_on,q.id").map_err(|e| e.to_string())?;
        let claims = stmt
            .query_map([cycle_id], |row| {
                Ok(Claim {
                    id: row.get(0)?,
                    activity_id: row.get(1)?,
                    activity_title: row.get(2)?,
                    completed_on: row.get(3)?,
                    amount_milli: row.get(4)?,
                    unit: row.get(5)?,
                    status: row.get(6)?,
                    changed_source: row.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        let mut totals = ClaimTotals::default();
        for claim in &claims {
            totals.add(claim)?;
        }
        Ok(ClaimLedger { claims, totals })
    }

    pub fn change_claim(
        &self,
        certification_id: &str,
        cycle_id: &str,
        as_of: &str,
        change: ClaimChange,
    ) -> Result<ClaimLedger, String> {
        let tx = self
            .connection
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        certtally_core::domain::civil_date(as_of).map_err(|e| e.to_string())?;
        let current = self.claim_ledger(certification_id, cycle_id)?;
        require_writable_cycle(&tx, certification_id, cycle_id)?;
        match change {
            ClaimChange::Create {
                activity_id,
                amount_milli,
                status,
            } => {
                if !(0..=MAX_SAFE).contains(&amount_milli) {
                    return Err("Invalid credit amount.".into());
                }
                let preview = self.cycle_credit_preview(certification_id, cycle_id, as_of)?;
                let unit = preview.unit.ok_or(
                    "Record renewal requirements with a credit unit before adding claims.",
                )?;
                let candidate = preview
                    .candidates
                    .into_iter()
                    .find(|c| c.activity_id == activity_id)
                    .ok_or("Activity is not available in this cycle.")?;
                unique_cycle_credit(&tx, certification_id, cycle_id, &activity_id, status)?;
                tx.execute("INSERT INTO cpe_claims (id,cycle_id,activity_id,activity_title,completed_on,amount_milli,unit,status) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)", params![Uuid::new_v4().to_string(),cycle_id,activity_id,candidate.title,candidate.completed_on,amount_milli,unit,status.as_str()]).map_err(|e| e.to_string())?;
            }
            ClaimChange::ReviewSource {
                claim_id,
                expected_source,
            } => {
                let claim = current
                    .claims
                    .iter()
                    .find(|entry| entry.id == claim_id)
                    .ok_or("Claim not found in this cycle.")?;
                if claim.changed_source.as_deref() != Some(expected_source.as_str()) {
                    return Err(
                        "Activity changed again. Refresh its credit details before reviewing."
                            .into(),
                    );
                }
                tx.execute(
                    "INSERT INTO claim_source_reviews(claim_id,basis) VALUES (?1,?2)",
                    params![claim_id, expected_source],
                )
                .map_err(|e| e.to_string())?;
            }
            ClaimChange::Correct {
                claim_id,
                previous_amount_milli,
                previous_status,
                amount_milli,
                status,
                reason,
            } => {
                let reason = reason.trim();
                if !(1..=2000).contains(&reason.chars().count())
                    || reason.chars().any(|c| c.is_control() && c != '\n')
                {
                    return Err("Enter a correction reason of 1–2000 characters.".into());
                }
                if !(0..=MAX_SAFE).contains(&amount_milli) {
                    return Err("Invalid credit amount.".into());
                }
                let claim = current
                    .claims
                    .iter()
                    .find(|c| c.id == claim_id)
                    .ok_or("Claim not found in this cycle.")?;
                if claim.amount_milli != previous_amount_milli
                    || claim.status != previous_status.as_str()
                {
                    return Err("Claim changed. Refresh before correcting it.".into());
                }
                if claim.amount_milli == amount_milli && claim.status == status.as_str() {
                    return Err("No claim change to record.".into());
                }
                if matches!(
                    status,
                    ClaimStatus::Suggested | ClaimStatus::Submitted | ClaimStatus::Accepted
                ) && (status != previous_status || amount_milli > previous_amount_milli)
                {
                    let preview = self.cycle_credit_preview(certification_id, cycle_id, as_of)?;
                    if preview.unit.as_deref() != Some(&claim.unit)
                        || !preview.candidates.iter().any(|c| {
                            c.activity_id == claim.activity_id
                                && c.completed_on == claim.completed_on
                        })
                    {
                        return Err("The underlying activity has changed and is no longer eligible for this claim. Review the activity before promoting it.".into());
                    }
                    if claim.changed_source.is_some() {
                        return Err("Review the updated activity credit details before changing this claim.".into());
                    }
                    unique_cycle_credit(
                        &tx,
                        certification_id,
                        cycle_id,
                        &claim.activity_id,
                        status,
                    )?;
                }
                let changed = tx.execute("UPDATE cpe_claims SET amount_milli=?1,status=?2,last_change_reason=?3 WHERE id=?4 AND cycle_id=?5 AND amount_milli=?6 AND status=?7", params![amount_milli,status.as_str(),reason,claim_id,cycle_id,previous_amount_milli,previous_status.as_str()]).map_err(|e| e.to_string())?;
                if changed != 1 {
                    return Err("Claim changed. Refresh before correcting it.".into());
                }
            }
        }
        let ledger = self.claim_ledger(certification_id, cycle_id)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(ledger)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renewal::CycleInput;
    use crate::{ActivityRecord, CertificationRecord};
    use certtally_core::templates::{TemplateData, TemplatePack};

    #[test]
    fn migrates_claim_history_and_preserves_assignments() {
        let root = tempfile::tempdir().unwrap();
        let mut connection = rusqlite::Connection::open(root.path().join("v10.db")).unwrap();
        crate::configure_at_version(&mut connection, crate::DEFAULT_WORKSPACE_ID, "Old", 10)
            .unwrap();
        connection.execute_batch("CREATE TEMP TABLE demo_day(today TEXT NOT NULL); INSERT INTO demo_day VALUES('2026-11-26');").unwrap();
        connection.execute_batch(include_str!("demo.sql")).unwrap();
        connection
            .execute(
                "UPDATE cpe_claims SET status='submitted' WHERE id='claim-demo-a1'",
                [],
            )
            .unwrap();
        connection
            .execute("DELETE FROM cpe_claims WHERE id='claim-demo-a2'", [])
            .unwrap();
        let before: i64 = connection
            .query_row("SELECT count(*) FROM claim_history", [], |r| r.get(0))
            .unwrap();
        crate::configure_at_version(&mut connection, crate::DEFAULT_WORKSPACE_ID, "Old", 11)
            .unwrap();
        let after: i64 = connection.query_row("SELECT count(*) FROM claim_history WHERE reason IS NULL AND previous_amount_milli IS NULL", [], |r| r.get(0)).unwrap();
        assert_eq!(before, after);
        let removed: i64 = connection.query_row("SELECT count(*) FROM claim_history WHERE claim_id='claim-demo-a2' AND action='removed'", [], |r| r.get(0)).unwrap();
        assert_eq!(removed, 1);
        assert!(connection
            .execute(
                "UPDATE cpe_claims SET amount_milli=1 WHERE id='claim-demo-a1'",
                []
            )
            .is_err());
        connection.execute("UPDATE cpe_claims SET amount_milli=11000,status='accepted',last_change_reason='Issuer correction' WHERE id='claim-demo-a1'", []).unwrap();
        let previous: i64 = connection
            .query_row(
                "SELECT previous_amount_milli FROM claim_history ORDER BY sequence DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(previous, 12000);
        let cap: String = connection
            .query_row(
                "SELECT cap_id FROM claim_category_assignments WHERE claim_id='claim-demo-a1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cap, "demo-cap");
    }

    #[test]
    fn persists_claims_and_separates_status_totals() {
        let root = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::open_default(root.path()).unwrap();
        let pack = TemplatePack::from_json(include_bytes!(
            "../../../templates/certifications/provider-starter-pack.json"
        ))
        .unwrap();
        let template = pack.templates.iter().find(|t| matches!(&t.data, TemplateData::Certification { requirements: Some(r), .. } if r.credit_unit.is_some())).unwrap();
        let cert = workspace
            .create_certification_with_template(
                CertificationRecord {
                    title: "Synthetic".into(),
                    kind: "renewable".into(),
                    issued_on: Some("2024-01-01".into()),
                    expires_on: Some("2026-12-31".into()),
                    ..Default::default()
                },
                Some(template),
            )
            .unwrap();
        workspace
            .record_cycle(
                &cert.id,
                &CycleInput {
                    starts_on: "2024-01-01".into(),
                    ends_on: "2026-12-31".into(),
                    notes: None,
                },
                true,
                Some(template),
            )
            .unwrap();
        let cycle = workspace.renewal_cycles(&cert.id).unwrap().remove(0);
        let activity = workspace
            .create_activity(ActivityRecord {
                title: "Synthetic course".into(),
                kind: "course".into(),
                status: "completed".into(),
                completed_on: Some("2024-05-01".into()),
                ..Default::default()
            })
            .unwrap();
        let create = || ClaimChange::Create {
            activity_id: activity.id.clone(),
            amount_milli: 1250,
            status: ClaimStatus::Suggested,
        };
        assert!(workspace
            .change_claim(&cert.id, &cycle.id, "2024-04-30", create())
            .is_err());
        let ledger = workspace
            .change_claim(&cert.id, &cycle.id, "2025-01-01", create())
            .unwrap();
        assert_eq!(ledger.totals.suggested, 1250);
        assert_eq!(ledger.totals.accepted, 0);
        assert!(workspace
            .change_claim(&cert.id, &cycle.id, "2025-01-01", create())
            .is_err());
        let id = ledger.claims[0].id.clone();
        let correct = |old_amount, old_status, amount, status, reason: &str| ClaimChange::Correct {
            claim_id: id.clone(),
            previous_amount_milli: old_amount,
            previous_status: old_status,
            amount_milli: amount,
            status,
            reason: reason.into(),
        };
        assert!(workspace
            .change_claim(
                "wrong",
                &cycle.id,
                "2025-01-01",
                correct(
                    1250,
                    ClaimStatus::Suggested,
                    1250,
                    ClaimStatus::Accepted,
                    "Confirmed"
                )
            )
            .is_err());
        assert!(workspace
            .change_claim(
                &cert.id,
                &cycle.id,
                "2025-01-01",
                correct(
                    1250,
                    ClaimStatus::Suggested,
                    1500,
                    ClaimStatus::Accepted,
                    " "
                )
            )
            .is_err());
        let ledger = workspace
            .change_claim(
                &cert.id,
                &cycle.id,
                "2025-01-01",
                correct(
                    1250,
                    ClaimStatus::Suggested,
                    1500,
                    ClaimStatus::Accepted,
                    "Issuer confirmed corrected total",
                ),
            )
            .unwrap();
        assert_eq!(ledger.totals.accepted, 1500);
        assert_eq!(ledger.totals.suggested, 0);
        assert!(workspace
            .change_claim(
                &cert.id,
                &cycle.id,
                "2025-01-01",
                correct(
                    1250,
                    ClaimStatus::Suggested,
                    0,
                    ClaimStatus::Rejected,
                    "Stale draft"
                )
            )
            .is_err());
        drop(workspace);
        let workspace = Workspace::open_default(root.path()).unwrap();
        assert_eq!(
            workspace
                .claim_ledger(&cert.id, &cycle.id)
                .unwrap()
                .totals
                .accepted,
            1500
        );
        let ledger = workspace
            .change_claim(
                &cert.id,
                &cycle.id,
                "2025-01-01",
                correct(
                    1500,
                    ClaimStatus::Accepted,
                    1500,
                    ClaimStatus::Excluded,
                    "Duplicate issuer submission",
                ),
            )
            .unwrap();
        assert_eq!(ledger.totals.accepted, 0);
        assert_eq!(ledger.totals.excluded, 1500);
        assert_eq!(ledger.claims.len(), 1);
        assert_eq!(ledger.claims[0].id, id);
        let history = workspace
            .route_report(&cert.id, &cycle.id, "2025-01-01")
            .unwrap()
            .claim_history;
        assert_eq!(history.len(), 3);
        assert_eq!(history[1].previous_amount_milli, Some(1250));
        assert_eq!(history[1].amount_milli, 1500);
        assert_eq!(history[1].action, "corrected");
        assert_eq!(
            history[1].reason.as_deref(),
            Some("Issuer confirmed corrected total")
        );
        assert_eq!(history[0].status.as_deref(), Some("excluded"));
        assert!(workspace
            .connection
            .execute("DELETE FROM cpe_claims WHERE id=?1", [&id])
            .is_err());
        assert!(workspace
            .connection
            .execute("DELETE FROM claim_history WHERE claim_id=?1", [&id])
            .is_err());
        assert!(workspace
            .change_claim(&cert.id, &cycle.id, "2025-01-01", create())
            .is_err());
        let ledger = workspace
            .change_claim(
                &cert.id,
                &cycle.id,
                "2025-01-01",
                correct(
                    1500,
                    ClaimStatus::Excluded,
                    1000,
                    ClaimStatus::Suggested,
                    "Reopened for review",
                ),
            )
            .unwrap();
        assert_eq!(ledger.totals.suggested, 1000);
    }
}
