use crate::Workspace;
use certtally_core::cpe::{ActivityCredit, CreditSource, CreditWindow};
use certtally_core::templates::TemplateData;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct CreditCandidate {
    pub activity_id: String,
    pub title: String,
    pub kind: String,
    pub provider: Option<String>,
    pub hours_milli: Option<i64>,
    pub official_credit_milli: Option<i64>,
    pub official_credit_unit: Option<String>,
    pub declared_credit_milli: Option<i64>,
    pub declared_credit_unit: Option<String>,
    pub evidence_required: Option<bool>,
    pub evidence_count: i64,
    pub completed_on: String,
    pub source: CreditSource,
    pub suggested_milli: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct CycleCreditPreview {
    pub unit: Option<String>,
    pub credit_ends_on: String,
    pub cycle_target_milli: Option<i64>,
    pub annual_target_milli: Option<i64>,
    pub candidates: Vec<CreditCandidate>,
}

impl Workspace {
    pub fn cycle_credit_preview(
        &self,
        certification_id: &str,
        cycle_id: &str,
        as_of: &str,
    ) -> Result<CycleCreditPreview, String> {
        let cycle = self
            .renewal_cycles(certification_id)?
            .into_iter()
            .find(|cycle| cycle.id == cycle_id)
            .ok_or("Renewal cycle not found for this certification.")?;
        let credit_ends_on: String = self
            .connection
            .query_row(
                "SELECT credit_ends_on FROM cycle_credit_windows WHERE id=?1",
                [cycle_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        let window = CreditWindow::new(&cycle.starts_on, &credit_ends_on, as_of)?;
        let requirements = cycle
            .template
            .as_ref()
            .and_then(|template| match &template.data {
                TemplateData::Certification { requirements, .. } => requirements.as_ref(),
                _ => None,
            });
        let unit = requirements.and_then(|rules| rules.credit_unit.clone());
        let mut candidates = Vec::new();
        let mut statement = self.connection.prepare("SELECT activity_id,count(*) FROM evidence_files WHERE activity_id IS NOT NULL AND evidence_type<>'payment' GROUP BY activity_id").map_err(|e| e.to_string())?;
        let evidence_counts = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })
            .map_err(|e| e.to_string())?
            .collect::<rusqlite::Result<std::collections::HashMap<_, _>>>()
            .map_err(|e| e.to_string())?;
        let own_award = self.award_activity(certification_id)?.map(|award| award.id);
        for activity in self.activities().map_err(|error| error.to_string())? {
            if own_award.as_ref() == Some(&activity.id) {
                continue;
            }
            let input = ActivityCredit {
                status: &activity.status,
                completed_on: activity.completed_on.as_deref(),
                archived: activity.archived,
                official: activity
                    .official_credit_milli
                    .zip(activity.official_credit_unit.as_deref()),
                declared: activity
                    .claimed_credit_milli
                    .zip(activity.claimed_credit_unit.as_deref()),
            };
            if let Some((source, suggested_milli)) = window.candidate(&input, unit.as_deref()) {
                let evidence_count = evidence_counts.get(&activity.id).copied().unwrap_or(0);
                candidates.push(CreditCandidate {
                    activity_id: activity.id,
                    title: activity.title,
                    kind: activity.kind,
                    provider: activity.provider,
                    hours_milli: activity.hours_milli,
                    official_credit_milli: activity.official_credit_milli,
                    official_credit_unit: activity.official_credit_unit,
                    declared_credit_milli: activity.claimed_credit_milli,
                    declared_credit_unit: activity.claimed_credit_unit,
                    evidence_required: activity.evidence_required,
                    evidence_count,
                    completed_on: activity.completed_on.ok_or("Missing completion date.")?,
                    source,
                    suggested_milli,
                });
            }
        }
        Ok(CycleCreditPreview {
            unit,
            credit_ends_on,
            cycle_target_milli: requirements.and_then(|rules| rules.cycle_minimum_milli),
            annual_target_milli: requirements.and_then(|rules| rules.annual_minimum_milli),
            candidates,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::renewal::CycleInput;
    use crate::{ActivityRecord, CertificationRecord, Workspace};

    #[test]
    fn preview_is_scoped_to_workspace_and_cycle() {
        let root = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::open_default(root.path()).unwrap();
        let cert = workspace
            .create_certification(CertificationRecord {
                title: "Synthetic".into(),
                kind: "renewable".into(),
                issued_on: Some("2024-01-01".into()),
                expires_on: Some("2026-12-31".into()),
                ..Default::default()
            })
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
                None,
            )
            .unwrap();
        let cycle = workspace.renewal_cycles(&cert.id).unwrap().remove(0);
        workspace
            .create_activity(ActivityRecord {
                title: "Synthetic course".into(),
                kind: "course".into(),
                status: "completed".into(),
                completed_on: Some("2024-05-01".into()),
                hours_milli: Some(2000),
                ..Default::default()
            })
            .unwrap();
        let preview = workspace
            .cycle_credit_preview(&cert.id, &cycle.id, "2025-01-01")
            .unwrap();
        assert_eq!(preview.candidates.len(), 1);
        assert_eq!(preview.candidates[0].suggested_milli, None);
        assert_eq!(preview.candidates[0].hours_milli, Some(2000));
        assert_eq!(preview.candidates[0].kind, "course");
        assert_eq!(preview.candidates[0].evidence_count, 0);
        assert_eq!(preview.cycle_target_milli, None);
        assert!(workspace
            .cycle_credit_preview(&cert.id, "missing", "2025-01-01")
            .is_err());
        let other = tempfile::tempdir().unwrap();
        let other_workspace = Workspace::open_default(other.path()).unwrap();
        assert!(other_workspace
            .cycle_credit_preview(&cert.id, &cycle.id, "2025-01-01")
            .is_err());
    }
}
