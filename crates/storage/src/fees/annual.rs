use super::{sql, text};
use crate::Workspace;
use certtally_core::domain::{civil_date, Money};
use rusqlite::{params, TransactionBehavior};
use serde::Deserialize;
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnnualFeeSchedule {
    pub title: String,
    pub first_due_on: String,
    pub years: u8,
    pub amount_minor: Option<i64>,
    pub currency: String,
    pub exponent: u8,
    pub certification_ids: Vec<String>,
    pub notes: Option<String>,
}

fn annual_dates(first: &str, years: u8) -> Result<Vec<String>, String> {
    civil_date(first).map_err(|e| e.to_string())?;
    if !(1..=10).contains(&years) {
        return Err("Choose between one and ten annual fees.".into());
    }
    let year: u32 = first[..4].parse().map_err(|_| "Invalid year.")?;
    let suffix = &first[4..];
    let mut result = Vec::with_capacity(usize::from(years));
    for offset in 0..u32::from(years) {
        let target = year + offset;
        if target > 9999 {
            return Err("Annual schedule exceeds the supported date range.".into());
        }
        let mut date = format!("{target:04}{suffix}");
        if suffix == "-02-29" && civil_date(&date).is_err() {
            date = format!("{target:04}-02-28");
        }
        civil_date(&date).map_err(|e| e.to_string())?;
        result.push(date);
    }
    Ok(result)
}

impl Workspace {
    pub fn save_annual_fees(&mut self, schedule: AnnualFeeSchedule) -> Result<usize, String> {
        self.save_membership_schedule(schedule, false)
    }
    pub fn save_membership_schedule(
        &mut self,
        schedule: AnnualFeeSchedule,
        isc2_amf: bool,
    ) -> Result<usize, String> {
        let dates = annual_dates(&schedule.first_due_on, schedule.years)?;
        if !text(&schedule.title, 120)
            || schedule.title.chars().any(char::is_control)
            || schedule.notes.as_ref().is_some_and(|s| !text(s, 20000))
            || schedule.amount_minor.is_some_and(|n| n > 1_000_000_000_000)
            || schedule.certification_ids.is_empty()
            || schedule.certification_ids.len() > 100
        {
            return Err("Invalid annual fee details. Link at least one certification.".into());
        }
        Money::new(
            schedule.amount_minor.unwrap_or(0),
            &schedule.currency,
            schedule.exponent,
        )
        .map_err(|e| e.to_string())?;
        let unique: HashSet<_> = schedule.certification_ids.iter().collect();
        if unique.len() != schedule.certification_ids.len() {
            return Err("Duplicate certification link.".into());
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql)?;
        for cert in &schedule.certification_ids {
            let active: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM certifications WHERE id=?1 AND archived=0)",
                    [cert],
                    |r| r.get(0),
                )
                .map_err(sql)?;
            if !active {
                return Err("A linked certification is missing or archived.".into());
            }
            for date in &dates {
                let conflict: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM fee_obligations f JOIN fee_certifications l ON l.fee_id=f.id WHERE l.certification_id=?1 AND (f.due_on IS NULL OR f.due_on=?2 OR (substr(f.due_on,1,4)=substr(?2,1,4) AND f.title=?3 COLLATE NOCASE)))", params![cert,date,schedule.title.trim()], |r| r.get(0)).map_err(sql)?;
                if conflict {
                    return Err(format!("Possible duplicate fee for {date}. Review existing obligations; add a separate fee manually if appropriate. Nothing was saved."));
                }
            }
        }
        for date in &dates {
            let id = Uuid::new_v4().to_string();
            tx.execute("INSERT INTO fee_obligations(id,title,due_on,amount_minor,currency,exponent,cycle_id,notes,waived) VALUES(?1,?2,?3,?4,?5,?6,NULL,?7,0)", params![id,schedule.title.trim(),date,schedule.amount_minor,schedule.currency,schedule.exponent,schedule.notes]).map_err(sql)?;
            if isc2_amf {
                tx.execute("INSERT INTO fee_amf VALUES(?1)", [&id])
                    .map_err(sql)?;
            }
            for cert in &schedule.certification_ids {
                tx.execute(
                    "INSERT INTO fee_certifications(fee_id,certification_id) VALUES(?1,?2)",
                    params![id, cert],
                )
                .map_err(sql)?;
            }
        }
        tx.commit().map_err(sql)?;
        Ok(dates.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annual_dates_preserve_original_leap_day_anchor() {
        assert_eq!(
            annual_dates("2024-02-29", 5).unwrap(),
            [
                "2024-02-29",
                "2025-02-28",
                "2026-02-28",
                "2027-02-28",
                "2028-02-29"
            ]
        );
        assert!(annual_dates("2025-02-29", 2).is_err());
        assert!(annual_dates("9999-12-31", 2).is_err());
        assert!(annual_dates("2026-01-01", 0).is_err());
        assert!(annual_dates("2026-01-01", 11).is_err());
    }

    fn schedule() -> AnnualFeeSchedule {
        AnnualFeeSchedule {
            title: "Membership".into(),
            first_due_on: "2026-02-28".into(),
            years: 3,
            amount_minor: Some(13500),
            currency: "USD".into(),
            exponent: 2,
            certification_ids: vec!["a".into(), "b".into()],
            notes: None,
        }
    }

    #[test]
    fn annual_batch_is_atomic_and_shared_fees_are_not_duplicated() {
        let root = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::open_default(root.path()).unwrap();
        workspace.connection.execute_batch("INSERT INTO certifications(id,title,kind) VALUES('a','A','renewable'),('b','B','renewable'); INSERT INTO fee_obligations(id,title,due_on,amount_minor,currency,exponent) VALUES('existing','Membership','2027-02-27',13500,'USD',2); INSERT INTO fee_certifications VALUES('existing','b');").unwrap();
        assert!(workspace.save_annual_fees(schedule()).is_err());
        assert_eq!(workspace.fees(None).unwrap().len(), 1);
        workspace.delete_fee("existing").unwrap();
        assert_eq!(workspace.save_annual_fees(schedule()).unwrap(), 3);
        let fees = workspace.fees(None).unwrap();
        assert_eq!(fees.len(), 3);
        assert!(fees.iter().all(|f| f.fee.certification_ids.len() == 2
            && f.fee.cycle_id.is_none()
            && f.paid_minor == 0));
        assert!(workspace.save_annual_fees(schedule()).is_err());
        assert_eq!(workspace.fees(None).unwrap().len(), 3);
        let mut bad = schedule();
        bad.certification_ids.push("missing".into());
        assert!(workspace.save_annual_fees(bad).is_err());
        assert_eq!(workspace.fees(None).unwrap().len(), 3);
    }
}
