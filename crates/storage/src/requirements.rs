use crate::Workspace;
use certtally_core::annual::{annual_report, AnnualReport};
use certtally_core::domain::civil_date;
use certtally_core::provider_rules::{
    group_progress, reference_for, GroupProgress, ProviderReference,
};
use certtally_core::templates::{AnnualPeriod, TemplateData};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MAX_SAFE: i64 = 9_007_199_254_740_991;

#[derive(Debug, Serialize)]
pub struct CategoryCap {
    pub id: String,
    pub label: String,
    pub maximum_milli: i64,
    pub accepted_milli: i64,
    pub excess_milli: i64,
}

#[derive(Debug, Serialize)]
pub struct Assignment {
    pub claim_id: String,
    pub cap_id: String,
}

#[derive(Debug, Serialize)]
pub struct CrossCredentialUse {
    pub activity: String,
    pub category: String,
    pub credentials: i64,
    pub maximum: u32,
}

#[derive(Debug, Serialize)]
pub struct RequirementsReport {
    pub cross_credential_excess: Vec<CrossCredentialUse>,
    pub cycle_target_milli: Option<i64>,
    pub accepted_milli: i64,
    pub annual: AnnualReport,
    pub caps: Vec<CategoryCap>,
    pub assignments: Vec<Assignment>,
    pub unclassified_accepted_milli: i64,
    pub provider_reference: Option<ProviderReference>,
    pub group_progress: Option<GroupProgress>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum CategoryChange {
    Save {
        id: Option<String>,
        label: String,
        maximum_milli: i64,
    },
    Remove {
        id: String,
    },
    Assign {
        claim_id: String,
        cap_id: Option<String>,
    },
}

fn add(total: &mut i64, amount: i64) -> Result<(), String> {
    *total = total
        .checked_add(amount)
        .filter(|n| *n <= MAX_SAFE)
        .ok_or("Credit total exceeds supported precision.")?;
    Ok(())
}

impl Workspace {
    pub fn requirements_report(
        &self,
        certification_id: &str,
        cycle_id: &str,
        as_of: &str,
    ) -> Result<RequirementsReport, String> {
        let date = civil_date(as_of).map_err(|e| e.to_string())?;
        let cycle = self
            .renewal_cycles(certification_id)?
            .into_iter()
            .find(|c| c.id == cycle_id)
            .ok_or("Renewal cycle not found for this certification.")?;
        let rules = cycle
            .template
            .as_ref()
            .and_then(|template| match &template.data {
                TemplateData::Certification { requirements, .. } => requirements.as_ref(),
                _ => None,
            });
        let ledger = self.claim_ledger(certification_id, cycle_id)?;
        let mut statement = self.connection.prepare("SELECT id,label,maximum_milli FROM cycle_category_caps WHERE cycle_id=?1 ORDER BY label COLLATE NOCASE,id").map_err(|e| e.to_string())?;
        let mut caps = statement
            .query_map([cycle_id], |r| {
                Ok(CategoryCap {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    maximum_milli: r.get(2)?,
                    accepted_milli: 0,
                    excess_milli: 0,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        let mut statement = self.connection.prepare("SELECT a.claim_id,a.cap_id FROM claim_category_assignments a JOIN cpe_claims c ON c.id=a.claim_id WHERE c.cycle_id=?1 ORDER BY a.claim_id").map_err(|e| e.to_string())?;
        let assignments = statement
            .query_map([cycle_id], |r| {
                Ok(Assignment {
                    claim_id: r.get(0)?,
                    cap_id: r.get(1)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        let mut accepted_milli = 0;
        let mut unclassified_accepted_milli = 0;
        let provider_reference = cycle
            .template
            .as_ref()
            .filter(|t| t.effective_on.as_deref().is_none_or(|d| d <= as_of))
            .map(reference_for)
            .transpose()?
            .flatten();
        let eco = provider_reference
            .as_ref()
            .is_some_and(|r| r.template_id.starts_with("isaca."));
        let mut cross_credential_excess = Vec::new();
        let payload = cycle
            .template
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| e.to_string())?;
        let mut accepted = Vec::new();
        for claim in ledger.claims.into_iter().filter(|c| c.status == "accepted") {
            if civil_date(&claim.completed_on).map_err(|e| e.to_string())? > date {
                continue;
            }
            add(&mut accepted_milli, claim.amount_milli)?;
            let counts_for_year;
            if let Some(assignment) = assignments.iter().find(|a| a.claim_id == claim.id) {
                let cap = caps
                    .iter_mut()
                    .find(|c| c.id == assignment.cap_id)
                    .ok_or("Invalid category assignment.")?;
                counts_for_year = !eco
                    || claim.completed_on.as_str() < "2027-01-01"
                    || cap.label.eq_ignore_ascii_case("ECO aligned");
                if let Some(maximum) = provider_reference
                    .as_ref()
                    .and_then(|r| {
                        r.categories
                            .iter()
                            .find(|cat| cat.label.eq_ignore_ascii_case(&cap.label))
                    })
                    .and_then(|cat| cat.max_certifications)
                {
                    let count:i64=self.connection.query_row("SELECT count(DISTINCT r.certification_id) FROM cpe_claims q JOIN renewal_cycles r ON r.id=q.cycle_id JOIN cycle_template_snapshots t ON t.cycle_id=r.id WHERE q.activity_id=?1 AND q.status IN ('accepted','submitted') AND r.status<>'superseded' AND q.completed_on<=?2 AND t.payload=?3",params![claim.activity_id,as_of,payload],|row|row.get(0)).map_err(|e|e.to_string())?;
                    if count > i64::from(maximum) {
                        cross_credential_excess.push(CrossCredentialUse {
                            activity: claim.activity_title.clone(),
                            category: cap.label.clone(),
                            credentials: count,
                            maximum,
                        });
                    }
                }
                add(&mut cap.accepted_milli, claim.amount_milli)?;
            } else {
                counts_for_year = !eco || claim.completed_on.as_str() < "2027-01-01";
                add(&mut unclassified_accepted_milli, claim.amount_milli)?;
            }
            if counts_for_year {
                accepted.push((claim.completed_on, claim.amount_milli));
            }
        }
        for cap in &mut caps {
            cap.excess_milli = (cap.accepted_milli - cap.maximum_milli).max(0);
        }
        let annual = annual_report(
            &cycle.starts_on,
            &cycle.ends_on,
            as_of,
            rules.map_or(AnnualPeriod::Unknown, |r| r.annual_period),
            rules.and_then(|r| r.annual_minimum_milli),
            &accepted,
        )?;
        let classified = |label: &str| {
            caps.iter()
                .find(|cap| cap.label.eq_ignore_ascii_case(label))
                .map_or(0, |cap| cap.accepted_milli)
        };
        let a = classified(if eco { "ECO aligned" } else { "Group A" });
        let b = if eco {
            classified("Other professional development").min(30_000)
        } else {
            classified("Group B")
        };
        let group_progress = provider_reference
            .as_ref()
            .and_then(|reference| group_progress(reference, a, b, accepted_milli - a - b));
        Ok(RequirementsReport {
            cross_credential_excess,
            cycle_target_milli: rules.and_then(|r| r.cycle_minimum_milli),
            accepted_milli,
            annual,
            caps,
            assignments,
            unclassified_accepted_milli,
            provider_reference,
            group_progress,
        })
    }

    pub fn change_category_cap(
        &self,
        certification_id: &str,
        cycle_id: &str,
        as_of: &str,
        change: CategoryChange,
    ) -> Result<RequirementsReport, String> {
        let tx = self
            .connection
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        crate::claims::require_writable_cycle(&tx, certification_id, cycle_id)?;
        let report = self.requirements_report(certification_id, cycle_id, as_of)?;
        match change {
            CategoryChange::Save {
                id,
                label,
                maximum_milli,
            } => {
                let label = label.trim();
                if !(1..=120).contains(&label.chars().count())
                    || label.chars().any(char::is_control)
                    || !(0..=MAX_SAFE).contains(&maximum_milli)
                {
                    return Err("Invalid category name or limit.".into());
                }
                let known_unit: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM renewal_cycles r JOIN program_versions p ON p.id=r.program_version_id WHERE r.id=?1 AND p.credit_unit IS NOT NULL)", [cycle_id], |r| r.get(0)).map_err(|e| e.to_string())?;
                if !known_unit {
                    return Err("Record a credit unit before adding limits.".into());
                }
                if let Some(id) = id {
                    if tx.execute("UPDATE cycle_category_caps SET label=?1,maximum_milli=?2 WHERE id=?3 AND cycle_id=?4", params![label,maximum_milli,id,cycle_id]).map_err(|e| e.to_string())? != 1 { return Err("Category not found in this cycle.".into()); }
                } else {
                    if report.caps.len() >= 100 {
                        return Err("At most 100 categories per cycle.".into());
                    }
                    tx.execute("INSERT INTO cycle_category_caps (id,cycle_id,label,maximum_milli) VALUES (?1,?2,?3,?4)", params![Uuid::new_v4().to_string(),cycle_id,label,maximum_milli]).map_err(|e| e.to_string())?;
                }
            }
            CategoryChange::Remove { id } => {
                if tx
                    .execute(
                        "DELETE FROM cycle_category_caps WHERE id=?1 AND cycle_id=?2",
                        params![id, cycle_id],
                    )
                    .map_err(|e| e.to_string())?
                    != 1
                {
                    return Err("Category not found in this cycle.".into());
                }
            }
            CategoryChange::Assign { claim_id, cap_id } => {
                let valid: bool = tx
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM cpe_claims WHERE id=?1 AND cycle_id=?2)",
                        params![claim_id, cycle_id],
                        |r| r.get(0),
                    )
                    .map_err(|e| e.to_string())?;
                if !valid {
                    return Err("Claim not found in this cycle.".into());
                }
                if let Some(cap_id) = cap_id {
                    tx.execute("INSERT INTO claim_category_assignments (claim_id,cap_id) VALUES (?1,?2) ON CONFLICT(claim_id) DO UPDATE SET cap_id=excluded.cap_id", params![claim_id,cap_id]).map_err(|e| e.to_string())?;
                } else {
                    tx.execute(
                        "DELETE FROM claim_category_assignments WHERE claim_id=?1",
                        [claim_id],
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }
        let report = self.requirements_report(certification_id, cycle_id, as_of)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claims::{ClaimChange, ClaimStatus};
    use crate::renewal::CycleInput;
    use crate::{ActivityRecord, CertificationRecord};
    use certtally_core::templates::TemplatePack;

    #[test]
    fn limits_report_excess_without_rewriting_accepted_claims() {
        let root = tempfile::tempdir().unwrap();
        let mut ws = Workspace::open_default(root.path()).unwrap();
        let pack = TemplatePack::from_json(include_bytes!(
            "../../../templates/certifications/provider-starter-pack.json"
        ))
        .unwrap();
        let template = pack.templates.iter().find(|t| matches!(&t.data, TemplateData::Certification { requirements: Some(r), .. } if r.credit_unit.is_some())).unwrap();
        let cert = ws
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
        ws.record_cycle(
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
        let cycle = ws.renewal_cycles(&cert.id).unwrap().remove(0);
        let activity = ws
            .create_activity(ActivityRecord {
                title: "Synthetic course".into(),
                kind: "course".into(),
                status: "completed".into(),
                completed_on: Some("2024-05-01".into()),
                ..Default::default()
            })
            .unwrap();
        let ledger = ws
            .change_claim(
                &cert.id,
                &cycle.id,
                "2025-01-01",
                ClaimChange::Create {
                    activity_id: activity.id,
                    amount_milli: 2000,
                    status: ClaimStatus::Accepted,
                },
            )
            .unwrap();
        let claim_id = ledger.claims[0].id.clone();
        let change = |change| ws.change_category_cap(&cert.id, &cycle.id, "2025-01-01", change);
        let report = change(CategoryChange::Save {
            id: None,
            label: "Issuer category".into(),
            maximum_milli: 1000,
        })
        .unwrap();
        assert_eq!(report.unclassified_accepted_milli, 2000);
        let cap_id = report.caps[0].id.clone();
        assert!(change(CategoryChange::Assign {
            claim_id: claim_id.clone(),
            cap_id: Some("wrong".into())
        })
        .is_err());
        let report = change(CategoryChange::Assign {
            claim_id: claim_id.clone(),
            cap_id: Some(cap_id.clone()),
        })
        .unwrap();
        assert_eq!(report.caps[0].excess_milli, 1000);
        assert_eq!(report.accepted_milli, 2000);
        assert_eq!(report.unclassified_accepted_milli, 0);
        assert!(change(CategoryChange::Remove { id: cap_id.clone() }).is_err());
        change(CategoryChange::Assign {
            claim_id,
            cap_id: None,
        })
        .unwrap();
        assert!(change(CategoryChange::Remove { id: cap_id })
            .unwrap()
            .caps
            .is_empty());
        assert_eq!(
            ws.claim_ledger(&cert.id, &cycle.id)
                .unwrap()
                .totals
                .accepted,
            2000
        );
    }
}
