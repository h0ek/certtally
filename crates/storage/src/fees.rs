mod annual;
pub use annual::AnnualFeeSchedule;

use crate::Workspace;
use certtally_core::domain::{civil_date, Money};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fee {
    pub id: String,
    pub title: String,
    pub due_on: Option<String>,
    pub amount_minor: Option<i64>,
    pub currency: String,
    pub exponent: u8,
    pub cycle_id: Option<String>,
    pub notes: Option<String>,
    pub waived: bool,
    pub certification_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Payment {
    pub id: String,
    pub fee_id: String,
    pub paid_on: String,
    pub amount_minor: i64,
    pub reference: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct FeeDetails {
    pub amf_grace_ends_on: Option<String>,
    pub fee: Fee,
    pub payments: Vec<Payment>,
    pub paid_minor: i64,
}

fn text(value: &str, max: usize) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= max
        && !value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}

fn sql(error: rusqlite::Error) -> String {
    error.to_string()
}

impl Workspace {
    pub fn fees(&self, certification_id: Option<&str>) -> Result<Vec<FeeDetails>, String> {
        let mut stmt = self.connection.prepare("SELECT id,title,due_on,amount_minor,currency,exponent,cycle_id,notes,waived FROM fee_obligations f WHERE ?1 IS NULL OR EXISTS (SELECT 1 FROM fee_certifications l WHERE l.fee_id=f.id AND l.certification_id=?1) ORDER BY due_on IS NULL,due_on,title,id").map_err(sql)?;
        let rows = stmt
            .query_map([certification_id], |r| {
                Ok(Fee {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    due_on: r.get(2)?,
                    amount_minor: r.get(3)?,
                    currency: r.get(4)?,
                    exponent: r.get(5)?,
                    cycle_id: r.get(6)?,
                    notes: r.get(7)?,
                    waived: r.get(8)?,
                    certification_ids: Vec::new(),
                })
            })
            .map_err(sql)?;
        let mut result = Vec::new();
        for row in rows {
            let mut fee = row.map_err(sql)?;
            let mut links = self.connection.prepare("SELECT certification_id FROM fee_certifications WHERE fee_id=?1 ORDER BY certification_id").map_err(sql)?;
            fee.certification_ids = links
                .query_map([&fee.id], |r| r.get(0))
                .map_err(sql)?
                .collect::<Result<_, _>>()
                .map_err(sql)?;
            let mut payments = self.connection.prepare("SELECT id,fee_id,paid_on,amount_minor,reference,notes FROM fee_payments WHERE fee_id=?1 ORDER BY paid_on,id").map_err(sql)?;
            let payments = payments
                .query_map([&fee.id], |r| {
                    Ok(Payment {
                        id: r.get(0)?,
                        fee_id: r.get(1)?,
                        paid_on: r.get(2)?,
                        amount_minor: r.get(3)?,
                        reference: r.get(4)?,
                        notes: r.get(5)?,
                    })
                })
                .map_err(sql)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(sql)?;
            let paid_minor = payments
                .iter()
                .try_fold(0_i64, |sum, p| sum.checked_add(p.amount_minor))
                .ok_or("Payment total overflow")?;
            if paid_minor > 1_000_000_000_000 {
                return Err("Payment total exceeds supported limit.".into());
            }
            let amf_grace_ends_on=self.connection.query_row("SELECT date(f.due_on,'+90 days') FROM fee_amf a JOIN fee_obligations f ON f.id=a.fee_id WHERE a.fee_id=?1",[&fee.id],|r|r.get::<_,Option<String>>(0)).optional().map_err(sql)?.flatten();
            result.push(FeeDetails {
                amf_grace_ends_on,
                fee,
                payments,
                paid_minor,
            });
        }
        Ok(result)
    }

    pub fn save_fee(&mut self, mut fee: Fee) -> Result<String, String> {
        if !text(&fee.title, 120)
            || fee.title.chars().any(char::is_control)
            || fee.notes.as_ref().is_some_and(|s| !text(s, 20000))
            || fee.certification_ids.len() > 100
            || fee.amount_minor.is_some_and(|n| n > 1_000_000_000_000)
        {
            return Err("Invalid fee details.".into());
        }
        Money::new(fee.amount_minor.unwrap_or(0), &fee.currency, fee.exponent)
            .map_err(|e| e.to_string())?;
        if let Some(date) = &fee.due_on {
            civil_date(date).map_err(|e| e.to_string())?;
        }
        let unique: HashSet<_> = fee.certification_ids.iter().map(String::as_str).collect();
        if unique.len() != fee.certification_ids.len() {
            return Err("Duplicate certification link.".into());
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql)?;
        if let Some(cycle) = &fee.cycle_id {
            let owner: String = tx
                .query_row(
                    "SELECT certification_id FROM renewal_cycles WHERE id=?1",
                    [cycle],
                    |r| r.get(0),
                )
                .map_err(sql)?;
            if !unique.contains(owner.as_str()) {
                return Err("Cycle must belong to a linked certification.".into());
            }
        }
        if fee.id.is_empty() {
            fee.id = Uuid::new_v4().to_string();
            tx.execute("INSERT INTO fee_obligations(id,title,due_on,amount_minor,currency,exponent,cycle_id,notes,waived) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",params![fee.id,fee.title.trim(),fee.due_on,fee.amount_minor,fee.currency,fee.exponent,fee.cycle_id,fee.notes,fee.waived]).map_err(sql)?;
        } else {
            if tx.execute("UPDATE fee_obligations SET title=?2,due_on=?3,amount_minor=?4,currency=?5,exponent=?6,cycle_id=?7,notes=?8,waived=?9 WHERE id=?1",params![fee.id,fee.title.trim(),fee.due_on,fee.amount_minor,fee.currency,fee.exponent,fee.cycle_id,fee.notes,fee.waived]).map_err(sql)? !=1 {return Err("Fee no longer exists.".into());}
            tx.execute("DELETE FROM fee_certifications WHERE fee_id=?1", [&fee.id])
                .map_err(sql)?;
        }
        for id in &fee.certification_ids {
            tx.execute(
                "INSERT INTO fee_certifications VALUES(?1,?2)",
                params![fee.id, id],
            )
            .map_err(sql)?;
        }
        tx.commit().map_err(sql)?;
        Ok(fee.id)
    }

    pub fn save_payment(&mut self, mut payment: Payment) -> Result<String, String> {
        civil_date(&payment.paid_on).map_err(|e| e.to_string())?;
        if !(1..=1_000_000_000_000).contains(&payment.amount_minor)
            || payment.reference.as_ref().is_some_and(|s| !text(s, 500))
            || payment.notes.as_ref().is_some_and(|s| !text(s, 20000))
        {
            return Err("Invalid payment details.".into());
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql)?;
        let today: String = tx
            .query_row("SELECT date('now','localtime')", [], |r| r.get(0))
            .map_err(sql)?;
        if payment.paid_on > today {
            return Err("Payment date cannot be in the future.".into());
        }
        let waived: bool = tx
            .query_row(
                "SELECT waived FROM fee_obligations WHERE id=?1",
                [&payment.fee_id],
                |r| r.get(0),
            )
            .map_err(sql)?;
        if waived {
            return Err("Cannot pay a waived fee.".into());
        }
        let other: i64 = tx
            .query_row(
                "SELECT COALESCE(SUM(amount_minor),0) FROM fee_payments WHERE fee_id=?1 AND id<>?2",
                params![payment.fee_id, payment.id],
                |r| r.get(0),
            )
            .map_err(sql)?;
        if other
            .checked_add(payment.amount_minor)
            .is_none_or(|sum| sum > 1_000_000_000_000)
        {
            return Err("Payment total exceeds supported limit.".into());
        }
        if payment.id.is_empty() {
            payment.id=Uuid::new_v4().to_string();
            tx.execute("INSERT INTO fee_payments(id,fee_id,paid_on,amount_minor,reference,notes) VALUES(?1,?2,?3,?4,?5,?6)",params![payment.id,payment.fee_id,payment.paid_on,payment.amount_minor,payment.reference,payment.notes]).map_err(sql)?;
        } else if tx.execute("UPDATE fee_payments SET paid_on=?3,amount_minor=?4,reference=?5,notes=?6 WHERE id=?1 AND fee_id=?2",params![payment.id,payment.fee_id,payment.paid_on,payment.amount_minor,payment.reference,payment.notes]).map_err(sql)?!=1 {return Err("Payment no longer exists.".into());}
        tx.commit().map_err(sql)?;
        Ok(payment.id)
    }

    pub fn delete_fee(&self, id: &str) -> Result<(), String> {
        if self
            .connection
            .execute("DELETE FROM fee_obligations WHERE id=?1", [id])
            .map_err(sql)?
            != 1
        {
            return Err("Fee no longer exists.".into());
        }
        Ok(())
    }
    pub fn delete_payment(&self, id: &str) -> Result<(), String> {
        if self
            .connection
            .execute("DELETE FROM fee_payments WHERE id=?1", [id])
            .map_err(sql)?
            != 1
        {
            return Err("Payment no longer exists.".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_fee_and_partial_payments_are_counted_once() {
        let root = tempfile::tempdir().unwrap();
        let mut workspace = Workspace::open_default(root.path()).unwrap();
        for id in ["a", "b"] {
            workspace
                .connection
                .execute(
                    "INSERT INTO certifications(id,title,kind) VALUES(?1,?1,'renewable')",
                    [id],
                )
                .unwrap();
        }
        let mut fee = Fee {
            id: String::new(),
            title: "Shared fee".into(),
            due_on: Some("2026-12-01".into()),
            amount_minor: Some(13500),
            currency: "USD".into(),
            exponent: 2,
            cycle_id: None,
            notes: None,
            waived: false,
            certification_ids: vec!["a".into(), "b".into()],
        };
        fee.id = workspace.save_fee(fee.clone()).unwrap();
        let mut payment = Payment {
            id: String::new(),
            fee_id: fee.id.clone(),
            paid_on: "2024-01-01".into(),
            amount_minor: 5000,
            reference: None,
            notes: None,
        };
        payment.id = workspace.save_payment(payment.clone()).unwrap();
        payment.amount_minor = 6000;
        workspace.save_payment(payment.clone()).unwrap();
        assert_eq!(workspace.fees(None).unwrap()[0].paid_minor, 6000);
        assert_eq!(workspace.fees(Some("a")).unwrap().len(), 1);
        assert_eq!(workspace.fees(Some("b")).unwrap().len(), 1);
        fee.currency = "EUR".into();
        assert!(workspace.save_fee(fee.clone()).is_err());
        assert!(workspace.delete_fee(&fee.id).is_err());
        workspace.delete_payment(&payment.id).unwrap();
        workspace.delete_fee(&fee.id).unwrap();
    }
}
