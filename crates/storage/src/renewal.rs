use crate::Workspace;
use certtally_core::domain::{civil_date, DateRange};
use certtally_core::templates::{CertificationKind, Template, TemplateData};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub mod correction;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CycleInput {
    pub starts_on: String,
    pub ends_on: String,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CycleRecord {
    pub id: String,
    pub starts_on: String,
    pub ends_on: String,
    pub status: String,
    pub notes: Option<String>,
    pub template: Option<Template>,
    pub event: Option<RenewalEvent>,
    pub voided: Option<correction::VoidRecord>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RenewalEvent {
    pub kind: String,
    pub occurred_on: String,
}

fn validate_input(input: &CycleInput) -> Result<(), String> {
    let start = civil_date(&input.starts_on).map_err(|e| e.to_string())?;
    let end = civil_date(&input.ends_on).map_err(|e| e.to_string())?;
    DateRange::new(start, end).map_err(|e| e.to_string())?;
    if input.notes.as_ref().is_some_and(|s| {
        s.chars().count() > 20_000
            || s.chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    }) {
        return Err("Invalid cycle notes.".into());
    }
    Ok(())
}

fn insert_program(
    tx: &rusqlite::Transaction<'_>,
    program_id: &str,
    template: &Template,
) -> Result<(), String> {
    let TemplateData::Certification {
        requirements: Some(r),
        ..
    } = &template.data
    else {
        return Err("Missing renewal requirements.".into());
    };
    let annual = serde_json::to_value(r.annual_period).map_err(|e| e.to_string())?;
    let cadence = serde_json::to_value(r.fee_cadence).map_err(|e| e.to_string())?;
    tx.execute(
        "INSERT INTO renewal_programs (id,name,provider) VALUES (?1,?2,?3)",
        params![program_id, template.title, template.provider],
    )
    .map_err(|e| e.to_string())?;
    tx.execute("INSERT INTO program_versions (id,program_id,revision,source_url,verified_on,effective_on,cycle_months,credit_unit,cycle_minimum_milli,annual_minimum_milli,annual_period,fee_cadence,fee_minor,fee_currency,fee_exponent) VALUES (?1,?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)", params![program_id, template.revision, template.sources.first().map(|s| s.url.as_str()), template.sources.first().and_then(|s| s.verified_on.as_deref()), template.effective_on, r.cycle_months, r.credit_unit, r.cycle_minimum_milli, r.annual_minimum_milli, annual.as_str(), cadence.as_str(), r.fee.as_ref().map(|f| f.minor_units), r.fee.as_ref().map(|f| f.currency.as_str()), r.fee.as_ref().map(|f| f.exponent)]).map_err(|e| e.to_string())?;
    Ok(())
}

fn separate_validity(template: Option<&Template>) -> Result<bool, String> {
    let Some(t) = template.filter(|t| t.id == "eccouncil.ceh") else {
        return Ok(false);
    };
    let bundled = certtally_core::templates::TemplatePack::from_json(include_bytes!(
        "../../../templates/certifications/provider-starter-pack.json"
    ))
    .map_err(|e| e.to_string())?;
    Ok(bundled.templates.iter().any(|known| known == t))
}

fn insert_cycle(
    tx: &rusqlite::Transaction<'_>,
    certification_id: &str,
    input: &CycleInput,
    status: &str,
    template: Option<&Template>,
) -> Result<String, String> {
    let id = Uuid::new_v4().to_string();
    let program = if let Some(template) = template {
        if template
            .effective_on
            .as_ref()
            .is_some_and(|date| date > &input.ends_on)
        {
            return Err("The selected rule revision takes effect after this cycle.".into());
        }
        template.validate().map_err(|e| e.to_string())?;
        match &template.data {
            TemplateData::Certification {
                kind: CertificationKind::Renewable,
                requirements: Some(_),
            } => Some(format!("cycle:{id}")),
            TemplateData::Certification {
                kind: CertificationKind::Renewable,
                requirements: None,
            } => None,
            _ => return Err("Choose a renewable certification template.".into()),
        }
    } else {
        None
    };
    if let (Some(template), Some(program_id)) = (template, program.as_ref()) {
        insert_program(tx, program_id, template)?;
    }
    tx.execute("INSERT INTO renewal_cycles (id,certification_id,program_version_id,starts_on,ends_on,status,notes) VALUES (?1,?2,?3,?4,?5,?6,?7)", params![id, certification_id, program, input.starts_on, input.ends_on, status, input.notes]).map_err(|e| e.to_string())?;
    if let Some(template) = template {
        let payload = serde_json::to_string(template).map_err(|e| e.to_string())?;
        tx.execute("INSERT INTO cycle_template_snapshots (cycle_id,template_id,template_revision,payload) VALUES (?1,?2,?3,?4)", params![id,template.id,template.revision,payload]).map_err(|e| e.to_string())?;
        if separate_validity(Some(template))? {
            tx.execute("INSERT INTO independent_credit_periods VALUES (?1)", [&id])
                .map_err(|e| e.to_string())?;
        }
        if template.id.starts_with("isc2.")
            && certtally_core::provider_rules::reference_for(template)?.is_some()
        {
            tx.execute("INSERT INTO cycle_credit_grace VALUES (?1,90)", [&id])
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(id)
}

impl Workspace {
    pub fn renewal_cycles(&self, certification_id: &str) -> Result<Vec<CycleRecord>, String> {
        if self
            .certification(certification_id)
            .map_err(|e| e.to_string())?
            .is_none()
        {
            return Err("Certification no longer exists.".into());
        }
        let mut statement = self.connection.prepare("SELECT id,starts_on,ends_on,status,notes FROM renewal_cycles WHERE certification_id=?1 ORDER BY starts_on DESC,id").map_err(|e| e.to_string())?;
        let rows = statement
            .query_map([certification_id], |row| {
                Ok(CycleRecord {
                    id: row.get(0)?,
                    starts_on: row.get(1)?,
                    ends_on: row.get(2)?,
                    status: row.get(3)?,
                    notes: row.get(4)?,
                    template: None,
                    event: None,
                    voided: None,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut result = rows
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        for cycle in &mut result {
            let stored: Option<(String,u32,String)> = self.connection.query_row("SELECT template_id,template_revision,payload FROM cycle_template_snapshots WHERE cycle_id=?1", [&cycle.id], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).optional().map_err(|e| e.to_string())?;
            if let Some((id, revision, payload)) = stored {
                let template: Template =
                    serde_json::from_str(&payload).map_err(|e| e.to_string())?;
                template.validate().map_err(|e| e.to_string())?;
                if template.id != id || template.revision != revision {
                    return Err("Invalid cycle template snapshot.".into());
                }
                cycle.template = Some(template);
            }
            cycle.voided = correction::void_record(&self.connection, &cycle.id)?;
            cycle.event = self.connection.query_row("SELECT kind,occurred_on FROM credential_events WHERE renewal_cycle_id=?1 AND kind IN ('renewed','reinstated') ORDER BY occurred_on,id LIMIT 1", [&cycle.id], |row| Ok(RenewalEvent { kind: row.get(0)?, occurred_on: row.get(1)? })).optional().map_err(|e| e.to_string())?;
        }
        Ok(result)
    }

    pub fn record_cycle(
        &mut self,
        certification_id: &str,
        input: &CycleInput,
        current: bool,
        template: Option<&Template>,
    ) -> Result<(), String> {
        validate_input(input)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let (kind, issued, expiry): (String, Option<String>, Option<String>) = tx
            .query_row(
                "SELECT kind,issued_on,expires_on FROM certifications WHERE id=?1 AND archived=0",
                [certification_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .map_err(|e| e.to_string())?;
        if kind != "renewable" {
            return Err("Renewal cycles require a renewable certification.".into());
        }
        if issued.as_ref().is_some_and(|date| date > &input.starts_on) {
            return Err("Cycle cannot start before the original issue date.".into());
        }
        if current {
            if !separate_validity(template)? && expiry.as_ref() != Some(&input.ends_on) {
                return Err("Current cycle must end on the recorded expiration date.".into());
            }
            let count: i64 = tx.query_row("SELECT count(*) FROM renewal_cycles WHERE certification_id=?1 AND status='recorded'", [certification_id], |row| row.get(0)).map_err(|e| e.to_string())?;
            if count != 0 {
                return Err("A current cycle already exists. Use Record renewal.".into());
            }
        } else if !separate_validity(template)?
            && expiry.as_ref().is_some_and(|date| date <= &input.ends_on)
        {
            return Err("Historical cycle must end before the current expiration date.".into());
        }
        insert_cycle(
            &tx,
            certification_id,
            input,
            if current { "recorded" } else { "closed" },
            template,
        )?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn record_renewal(
        &mut self,
        certification_id: &str,
        previous_id: &str,
        input: &CycleInput,
        event_kind: &str,
        occurred_on: &str,
        template: Option<&Template>,
    ) -> Result<(), String> {
        validate_input(input)?;
        civil_date(occurred_on).map_err(|e| e.to_string())?;
        if !matches!(event_kind, "renewed" | "reinstated") || occurred_on > input.ends_on.as_str() {
            return Err("Invalid renewal event or date.".into());
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let (old_start, old_end, status, expiry): (String,String,String,Option<String>) = tx.query_row("SELECT r.starts_on,r.ends_on,r.status,c.expires_on FROM renewal_cycles r JOIN certifications c ON c.id=r.certification_id WHERE r.id=?1 AND c.id=?2 AND c.kind='renewable' AND c.archived=0", params![previous_id,certification_id], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?))).map_err(|e| e.to_string())?;
        let today: String = tx
            .query_row("SELECT date('now','localtime')", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        if occurred_on > today.as_str() {
            return Err("An actual confirmation cannot be dated in the future.".into());
        }
        let early = input.starts_on <= old_end
            && input.starts_on.as_str() == occurred_on
            && input.starts_on > old_start
            && input.ends_on > old_end
            && template.and_then(|t| t.policy.as_ref()).is_some_and(|p| {
                p.renewal_anchor == certtally_core::templates::RenewalAnchor::CompletionDate
            });
        let old_separate: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM independent_credit_periods WHERE cycle_id=?1)",
                [previous_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if status != "recorded"
            || (!old_separate && expiry.as_ref() != Some(&old_end))
            || (input.starts_on <= old_end && !early)
            || occurred_on < old_start.as_str()
        {
            return Err("Renewal must follow the current recorded cycle without overlap.".into());
        }
        let later: i64 = tx
            .query_row(
                "SELECT count(*) FROM renewal_cycles WHERE certification_id=?1 AND status<>'superseded' AND starts_on>?2",
                params![certification_id, old_start],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if later != 0 {
            return Err("A later cycle is already recorded.".into());
        }
        tx.execute(
            "UPDATE renewal_cycles SET status='renewed' WHERE id=?1",
            [previous_id],
        )
        .map_err(|e| e.to_string())?;
        let shortening_sequence = if early {
            let prior_day: String = tx
                .query_row("SELECT date(?1,'-1 day')", [occurred_on], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            tx.execute("INSERT INTO cycle_corrections(cycle_id,previous_starts_on,previous_ends_on,starts_on,ends_on,reason) VALUES(?1,?2,?3,?2,?4,'Early renewal confirmed by issuer; successor starts on completion')",params![previous_id,old_start,old_end,prior_day]).map_err(|e|e.to_string())?;
            let sequence = tx.last_insert_rowid();
            tx.execute(
                "UPDATE renewal_cycles SET ends_on=?1 WHERE id=?2",
                params![prior_day, previous_id],
            )
            .map_err(|e| e.to_string())?;
            Some(sequence)
        } else {
            None
        };
        let id = insert_cycle(&tx, certification_id, input, "recorded", template)?;
        tx.execute(
            "INSERT INTO cycle_renewal_origins(cycle_id,previous_cycle_id,previous_expiry,shortening_sequence) VALUES (?1,?2,?3,?4)",
            params![id, previous_id, expiry, shortening_sequence],
        ).map_err(|e| e.to_string())?;
        if !separate_validity(template)? {
            tx.execute(
                "UPDATE certifications SET expires_on=?1 WHERE id=?2",
                params![input.ends_on, certification_id],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.execute("INSERT INTO credential_events (id,certification_id,renewal_cycle_id,kind,occurred_on) VALUES (?1,?2,?3,?4,?5)", params![Uuid::new_v4().to_string(),certification_id,id,event_kind,occurred_on]).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CertificationRecord;
    use certtally_core::templates::TemplatePack;

    fn certification(workspace: &Workspace, kind: &str) -> CertificationRecord {
        workspace
            .create_certification_with_template(
                CertificationRecord {
                    title: "Synthetic credential".into(),
                    kind: kind.into(),
                    issued_on: Some("2022-01-01".into()),
                    expires_on: if kind == "lifetime" {
                        None
                    } else {
                        Some("2025-12-31".into())
                    },
                    ..Default::default()
                },
                None,
            )
            .unwrap()
    }

    fn period(start: &str, end: &str) -> CycleInput {
        CycleInput {
            starts_on: start.into(),
            ends_on: end.into(),
            notes: None,
        }
    }

    fn template() -> Template {
        TemplatePack::from_json(include_bytes!(
            "../../../templates/examples/example-pack.json"
        ))
        .unwrap()
        .templates
        .remove(0)
    }

    #[test]
    fn records_history_and_renews_with_independent_rule_snapshots() {
        let root = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::open_default(root.path()).unwrap();
        let cert = certification(&workspace, "renewable");
        let old = template();
        workspace
            .record_cycle(&cert.id, &period("2022-01-01", "2022-12-31"), false, None)
            .unwrap();
        workspace
            .record_cycle(
                &cert.id,
                &period("2023-01-01", "2025-12-31"),
                true,
                Some(&old),
            )
            .unwrap();
        let current = workspace.renewal_cycles(&cert.id).unwrap().remove(0);
        let mut next = old.clone();
        next.revision = 2;
        workspace
            .record_renewal(
                &cert.id,
                &current.id,
                &period("2026-01-01", "2028-12-31"),
                "renewed",
                "2025-11-01",
                Some(&next),
            )
            .unwrap();
        drop(workspace);
        let workspace = Workspace::open_default(root.path()).unwrap();
        let cycles = workspace.renewal_cycles(&cert.id).unwrap();
        assert_eq!(cycles.len(), 3);
        assert_eq!(cycles[0].status, "recorded");
        assert_eq!(cycles[0].template, Some(next));
        assert_eq!(cycles[0].event.as_ref().unwrap().occurred_on, "2025-11-01");
        assert_eq!(cycles[1].status, "renewed");
        assert_eq!(cycles[1].template, Some(old));
        assert!(cycles[2].template.is_none());
        assert_eq!(
            workspace
                .certification(&cert.id)
                .unwrap()
                .unwrap()
                .expires_on
                .as_deref(),
            Some("2028-12-31")
        );
        let amount: i64 = workspace.connection.query_row("SELECT cycle_minimum_milli FROM program_versions p JOIN renewal_cycles r ON r.program_version_id=p.id WHERE r.id=?1", [&cycles[0].id], |row| row.get(0)).unwrap();
        assert_eq!(amount, 60_000);
    }

    #[test]
    fn rejects_bad_dates_overlap_wrong_kind_and_direct_expiry_change() {
        let root = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::open_default(root.path()).unwrap();
        let mut cert = certification(&workspace, "renewable");
        let lifetime = certification(&workspace, "lifetime");
        assert!(workspace
            .record_cycle(
                &lifetime.id,
                &period("2023-01-01", "2023-12-31"),
                false,
                None
            )
            .is_err());
        assert!(workspace
            .record_cycle(&cert.id, &period("2023-02-30", "2023-12-31"), false, None)
            .is_err());
        assert!(workspace
            .record_cycle(&cert.id, &period("2023-01-01", "2025-12-30"), true, None)
            .is_err());
        workspace
            .record_cycle(&cert.id, &period("2023-01-01", "2025-12-31"), true, None)
            .unwrap();
        assert!(workspace
            .record_cycle(&cert.id, &period("2022-01-01", "2023-01-01"), false, None)
            .is_err());
        assert!(workspace
            .record_cycle(&cert.id, &period("2023-01-01", "2025-12-31"), true, None)
            .is_err());
        cert.expires_on = Some("2027-12-31".into());
        assert!(workspace.update_certification_checked(&cert).is_err());
        assert_eq!(workspace.renewal_cycles(&cert.id).unwrap().len(), 1);
    }

    #[test]
    fn failed_renewal_rolls_back_every_change() {
        let root = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::open_default(root.path()).unwrap();
        let cert = certification(&workspace, "renewable");
        workspace
            .record_cycle(&cert.id, &period("2023-01-01", "2025-12-31"), true, None)
            .unwrap();
        let current = workspace.renewal_cycles(&cert.id).unwrap().remove(0);
        workspace.connection.execute_batch("CREATE TRIGGER fail_event BEFORE INSERT ON credential_events BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
        assert!(workspace
            .record_renewal(
                &cert.id,
                &current.id,
                &period("2026-01-01", "2028-12-31"),
                "renewed",
                "2025-12-01",
                Some(&template())
            )
            .is_err());
        let cycles = workspace.renewal_cycles(&cert.id).unwrap();
        assert_eq!(cycles.len(), 1);
        assert_eq!(cycles[0].status, "recorded");
        assert_eq!(workspace.certification(&cert.id).unwrap(), Some(cert));
        let count: i64 = workspace
            .connection
            .query_row("SELECT count(*) FROM program_versions", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn renewal_cannot_target_another_certification_or_workspace() {
        let root = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::open_default(root.path()).unwrap();
        let cert = certification(&workspace, "renewable");
        let second = certification(&workspace, "renewable");
        workspace
            .record_cycle(&cert.id, &period("2023-01-01", "2025-12-31"), true, None)
            .unwrap();
        let current = workspace.renewal_cycles(&cert.id).unwrap().remove(0);
        let next = period("2026-01-01", "2028-12-31");
        assert!(workspace
            .record_renewal(
                &second.id,
                &current.id,
                &next,
                "renewed",
                "2025-12-01",
                None
            )
            .is_err());
        assert!(workspace
            .record_renewal(
                &cert.id,
                &current.id,
                &period("2025-12-31", "2028-12-31"),
                "renewed",
                "2025-12-01",
                None
            )
            .is_err());
        let other = Workspace::create(root.path(), "Other").unwrap();
        let mut other = Workspace::open_existing(root.path(), &other.id).unwrap();
        assert!(other.record_cycle(&cert.id, &next, false, None).is_err());
        assert!(other.renewal_cycles(&cert.id).is_err());
    }
}
