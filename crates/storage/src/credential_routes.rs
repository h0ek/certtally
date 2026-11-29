use crate::Workspace;
use certtally_core::domain::civil_date;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct AwardActivity {
    pub id: String,
    pub title: String,
    pub completed_on: String,
}

#[derive(Debug, Serialize)]
pub struct RouteSource {
    pub id: String,
    pub title: String,
    pub occurred_on: String,
    pub kind: String,
}

#[derive(Debug, Serialize)]
pub struct RouteRecord {
    pub id: String,
    pub kind: String,
    pub source_title: String,
    pub occurred_on: String,
    pub status: String,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ClaimHistoryEntry {
    pub sequence: i64,
    pub activity_title: String,
    pub completed_on: String,
    pub amount_milli: i64,
    pub unit: String,
    pub previous_status: Option<String>,
    pub status: Option<String>,
    pub action: String,
    pub recorded_at: String,
    pub previous_amount_milli: Option<i64>,
    pub reason: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RouteReport {
    pub sources: Vec<RouteSource>,
    pub records: Vec<RouteRecord>,
    pub claim_history: Vec<ClaimHistoryEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum RouteChange {
    Create {
        kind: String,
        source_id: Option<String>,
        title: Option<String>,
        occurred_on: Option<String>,
        status: String,
        notes: Option<String>,
    },
    SetStatus {
        id: String,
        status: String,
    },
    Remove {
        id: String,
    },
}

fn valid_status(status: &str) -> bool {
    matches!(status, "recorded" | "submitted" | "confirmed" | "rejected")
}

fn valid_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

impl Workspace {
    pub fn award_activity(&self, certification_id: &str) -> Result<Option<AwardActivity>, String> {
        if self
            .certification(certification_id)
            .map_err(|e| e.to_string())?
            .is_none()
        {
            return Err("Certification not found.".into());
        }
        self.connection.query_row("SELECT a.id,a.title,a.completed_on FROM credential_events e JOIN activities a ON a.id=e.activity_id WHERE e.certification_id=?1 AND e.kind='awarded'", [certification_id], |r| Ok(AwardActivity { id:r.get(0)?, title:r.get(1)?, completed_on:r.get(2)? })).optional().map_err(|e| e.to_string())
    }

    pub fn change_award_activity(
        &self,
        certification_id: &str,
        as_of: &str,
        remove: bool,
    ) -> Result<Option<AwardActivity>, String> {
        let today = civil_date(as_of).map_err(|e| e.to_string())?;
        let tx = self
            .connection
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let existing = self.award_activity(certification_id)?;
        if remove {
            let award = existing.ok_or("No award activity recorded.")?;
            tx.execute("DELETE FROM credential_events WHERE certification_id=?1 AND activity_id=?2 AND kind='awarded'", params![certification_id,award.id]).map_err(|e| e.to_string())?;
            tx.execute("DELETE FROM activities WHERE id=?1", [&award.id])
                .map_err(|e| e.to_string())?;
        } else if existing.is_none() {
            let cert = self
                .certification(certification_id)
                .map_err(|e| e.to_string())?
                .ok_or("Certification not found.")?;
            let date = cert
                .issued_on
                .ok_or("Record the actual certification issue date first.")?;
            if cert.archived || civil_date(&date).map_err(|e| e.to_string())? > today {
                return Err(
                    "Only an issued, non-archived certification can be recorded as an award."
                        .into(),
                );
            }
            let title: String = format!("Award: {}", cert.title).chars().take(120).collect();
            let activity_id = Uuid::new_v4().to_string();
            tx.execute("INSERT INTO activities(id,title,provider,kind,status,completed_on,related_certification_id,notes) VALUES(?1,?2,?3,'custom','completed',?4,?5,'Certification award; claim credits only if the receiving issuer permits this separately from training or examination.')", params![activity_id,title,cert.provider,date,certification_id]).map_err(|e| e.to_string())?;
            tx.execute("INSERT INTO credential_events(id,certification_id,activity_id,kind,occurred_on) VALUES(?1,?2,?3,'awarded',?4)", params![Uuid::new_v4().to_string(),certification_id,activity_id,date]).map_err(|e| e.to_string())?;
        }
        let result = self.award_activity(certification_id)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(result)
    }

    pub fn route_report(
        &self,
        certification_id: &str,
        cycle_id: &str,
        as_of: &str,
    ) -> Result<RouteReport, String> {
        civil_date(as_of).map_err(|e| e.to_string())?;
        let cycle = self
            .renewal_cycles(certification_id)?
            .into_iter()
            .find(|c| c.id == cycle_id)
            .ok_or("Renewal cycle not found for this certification.")?;
        let mut stmt = self.connection.prepare("SELECT id,title,completed_on,CASE WHEN kind='exam' THEN 'exam' ELSE 'course' END FROM activities WHERE kind IN ('exam','course','training','learning_path') AND archived=0 AND status='completed' AND completed_on BETWEEN ?1 AND ?2 AND completed_on<=?3 UNION ALL SELECT id,title,issued_on,'higher_credential' FROM certifications WHERE id<>?4 AND archived=0 AND issued_on BETWEEN ?1 AND ?2 AND issued_on<=?3 ORDER BY 2,1").map_err(|e| e.to_string())?;
        let sources = stmt
            .query_map(
                params![cycle.starts_on, cycle.ends_on, as_of, certification_id],
                |r| {
                    Ok(RouteSource {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        occurred_on: r.get(2)?,
                        kind: r.get(3)?,
                    })
                },
            )
            .map_err(|e| e.to_string())?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        let mut stmt = self.connection.prepare("SELECT id,kind,source_title,occurred_on,status,notes FROM cycle_renewal_routes WHERE cycle_id=?1 ORDER BY occurred_on,id").map_err(|e| e.to_string())?;
        let records = stmt
            .query_map([cycle_id], |r| {
                Ok(RouteRecord {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    source_title: r.get(2)?,
                    occurred_on: r.get(3)?,
                    status: r.get(4)?,
                    notes: r.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        let mut stmt = self.connection.prepare("SELECT sequence,activity_title,completed_on,amount_milli,unit,previous_status,status,action,recorded_at,previous_amount_milli,reason FROM claim_history WHERE cycle_id=?1 ORDER BY sequence DESC").map_err(|e| e.to_string())?;
        let claim_history = stmt
            .query_map([cycle_id], |r| {
                Ok(ClaimHistoryEntry {
                    sequence: r.get(0)?,
                    activity_title: r.get(1)?,
                    completed_on: r.get(2)?,
                    amount_milli: r.get(3)?,
                    unit: r.get(4)?,
                    previous_status: r.get(5)?,
                    status: r.get(6)?,
                    action: r.get(7)?,
                    recorded_at: r.get(8)?,
                    previous_amount_milli: r.get(9)?,
                    reason: r.get(10)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        Ok(RouteReport {
            sources,
            records,
            claim_history,
        })
    }

    pub fn change_route(
        &self,
        certification_id: &str,
        cycle_id: &str,
        as_of: &str,
        change: RouteChange,
    ) -> Result<RouteReport, String> {
        let tx = self
            .connection
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let report = self.route_report(certification_id, cycle_id, as_of)?;
        if self
            .certification(certification_id)
            .map_err(|e| e.to_string())?
            .is_some_and(|cert| cert.archived)
        {
            return Err(
                "Restore the archived certification before changing its renewal routes.".into(),
            );
        }
        match change {
            RouteChange::Create {
                kind,
                source_id,
                title,
                occurred_on,
                status,
                notes,
            } => {
                if !valid_status(&status)
                    || notes.as_ref().is_some_and(|s| {
                        s.chars().count() > 20000
                            || s.chars()
                                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                    })
                {
                    return Err("Invalid status or notes.".into());
                }
                let (activity, credential, title, date) = if kind == "other" {
                    if source_id.is_some() {
                        return Err("Other route must use a manual description.".into());
                    }
                    (
                        None,
                        None,
                        title.ok_or("Enter a route description.")?,
                        occurred_on.ok_or("Enter the actual date.")?,
                    )
                } else {
                    let source_id = source_id.ok_or("Choose a recorded source.")?;
                    let source = report
                        .sources
                        .into_iter()
                        .find(|s| s.id == source_id && s.kind == kind)
                        .ok_or("Source does not qualify for manual review in this cycle.")?;
                    let (activity, credential) = if kind == "higher_credential" {
                        (None, Some(source.id))
                    } else {
                        (Some(source.id), None)
                    };
                    (activity, credential, source.title, source.occurred_on)
                };
                if !valid_text(&title, 120)
                    || civil_date(&date).map_err(|e| e.to_string())?
                        > civil_date(as_of).map_err(|e| e.to_string())?
                {
                    return Err("Invalid route title or future date.".into());
                }
                tx.execute("INSERT INTO cycle_renewal_routes(id,cycle_id,kind,activity_id,source_certification_id,source_title,occurred_on,status,notes) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)", params![Uuid::new_v4().to_string(),cycle_id,kind,activity,credential,title,date,status,notes]).map_err(|e| e.to_string())?;
            }
            RouteChange::SetStatus { id, status } => {
                if !valid_status(&status) {
                    return Err("Invalid route status.".into());
                }
                if tx
                    .execute(
                        "UPDATE cycle_renewal_routes SET status=?1 WHERE id=?2 AND cycle_id=?3",
                        params![status, id, cycle_id],
                    )
                    .map_err(|e| e.to_string())?
                    != 1
                {
                    return Err("Route not found in this cycle.".into());
                }
            }
            RouteChange::Remove { id } => {
                if tx
                    .execute(
                        "DELETE FROM cycle_renewal_routes WHERE id=?1 AND cycle_id=?2",
                        params![id, cycle_id],
                    )
                    .map_err(|e| e.to_string())?
                    != 1
                {
                    return Err("Route not found in this cycle.".into());
                }
            }
        }
        let result = self.route_report(certification_id, cycle_id, as_of)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renewal::CycleInput;
    use crate::{ActivityRecord, CertificationRecord};

    fn certification(workspace: &Workspace, title: &str, date: &str) -> CertificationRecord {
        workspace
            .create_certification(CertificationRecord {
                title: title.into(),
                kind: "renewable".into(),
                issued_on: Some(date.into()),
                expires_on: Some("2026-12-31".into()),
                ..Default::default()
            })
            .unwrap()
    }

    #[test]
    fn award_is_idempotent_and_not_a_self_credit() {
        let root = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::open_default(root.path()).unwrap();
        let cert = certification(&workspace, "Synthetic award", "2024-01-01");
        workspace
            .record_cycle(
                &cert.id,
                &CycleInput {
                    starts_on: "2024-01-01".into(),
                    ends_on: "2026-12-31".into(),
                    notes: None,
                },
                true,
                None,
            )
            .unwrap();
        let cycle = workspace.renewal_cycles(&cert.id).unwrap().remove(0);
        assert!(workspace
            .change_award_activity(&cert.id, "2023-12-31", false)
            .is_err());
        let award = workspace
            .change_award_activity(&cert.id, "2025-01-01", false)
            .unwrap()
            .unwrap();
        assert_eq!(
            workspace
                .change_award_activity(&cert.id, "2025-01-01", false)
                .unwrap()
                .unwrap()
                .id,
            award.id
        );
        let activity = workspace.activity(&award.id).unwrap().unwrap();
        assert!(activity.hours_milli.is_none() && activity.official_credit_milli.is_none());
        assert!(workspace
            .cycle_credit_preview(&cert.id, &cycle.id, "2025-01-01")
            .unwrap()
            .candidates
            .is_empty());
        assert!(workspace
            .change_award_activity(&cert.id, "2025-01-01", true)
            .unwrap()
            .is_none());
        assert!(workspace.activity(&award.id).unwrap().is_none());
    }

    #[test]
    fn alternative_routes_are_scoped_and_do_not_renew() {
        let root = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::open_default(root.path()).unwrap();
        let cert = certification(&workspace, "Target", "2024-01-01");
        let source = certification(&workspace, "Other qualification", "2025-01-01");
        workspace
            .record_cycle(
                &cert.id,
                &CycleInput {
                    starts_on: "2024-01-01".into(),
                    ends_on: "2026-12-31".into(),
                    notes: None,
                },
                true,
                None,
            )
            .unwrap();
        let cycle = workspace.renewal_cycles(&cert.id).unwrap().remove(0);
        let exam = workspace
            .create_activity(ActivityRecord {
                title: "Exam".into(),
                kind: "exam".into(),
                status: "completed".into(),
                completed_on: Some("2025-02-01".into()),
                ..Default::default()
            })
            .unwrap();
        let route = |kind: &str, id: &str| RouteChange::Create {
            kind: kind.into(),
            source_id: Some(id.into()),
            title: None,
            occurred_on: None,
            status: "confirmed".into(),
            notes: None,
        };
        assert!(workspace
            .change_route(
                &cert.id,
                &cycle.id,
                "2025-02-01",
                route("higher_credential", &cert.id)
            )
            .is_err());
        assert!(workspace
            .change_route(&cert.id, &cycle.id, "2025-01-01", route("exam", &exam.id))
            .is_err());
        let report = workspace
            .change_route(
                &cert.id,
                &cycle.id,
                "2025-02-01",
                route("higher_credential", &source.id),
            )
            .unwrap();
        assert_eq!(report.records.len(), 1);
        assert!(workspace
            .change_route(
                &cert.id,
                &cycle.id,
                "2025-02-01",
                route("higher_credential", &source.id)
            )
            .is_err());
        let report = workspace
            .change_route(&cert.id, &cycle.id, "2025-02-01", route("exam", &exam.id))
            .unwrap();
        assert_eq!(report.records.len(), 2);
        assert_eq!(
            workspace
                .certification(&cert.id)
                .unwrap()
                .unwrap()
                .expires_on,
            cert.expires_on
        );
        assert!(workspace
            .claim_ledger(&cert.id, &cycle.id)
            .unwrap()
            .claims
            .is_empty());
        assert!(workspace
            .change_route(
                &source.id,
                &cycle.id,
                "2025-02-01",
                RouteChange::Remove {
                    id: report.records[0].id.clone()
                }
            )
            .is_err());
    }
}
