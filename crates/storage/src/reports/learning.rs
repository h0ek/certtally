use super::{decimal, table, ReportTable};
use rusqlite::{params, Connection};

const MONTHLY: &str = "SELECT substr(completed_on,1,7),count(*),sum(hours_milli),count(*)-count(hours_milli) FROM activities WHERE status='completed' AND completed_on<=?1 AND (?2='' OR substr(completed_on,1,4)=?2) GROUP BY 1 ORDER BY 1 DESC";
const BY_TYPE: &str = "SELECT kind,count(*),sum(hours_milli),count(*)-count(hours_milli) FROM activities WHERE status='completed' AND completed_on<=?1 AND (?2='' OR substr(completed_on,1,4)=?2) GROUP BY kind ORDER BY kind";
const DECLARED: &str = "SELECT claimed_credit_unit,count(*),sum(claimed_credit_milli) FROM activities WHERE status='completed' AND completed_on<=?1 AND claimed_credit_milli IS NOT NULL AND claimed_credit_unit IS NOT NULL AND (?2='' OR substr(completed_on,1,4)=?2) GROUP BY claimed_credit_unit ORDER BY 1";
const SPENDING: &str = "SELECT f.currency,f.exponent,sum(p.amount_minor),count(*) FROM fee_payments p JOIN fee_obligations f ON f.id=p.fee_id WHERE p.paid_on<=?1 AND substr(p.paid_on,1,4)=?2 GROUP BY 1,2 ORDER BY 1,2";

pub(super) fn append_learning(
    connection: &Connection,
    tables: &mut Vec<ReportTable>,
    as_of: &str,
    year: &str,
    overview_only: bool,
) -> Result<(), String> {
    let learning_year = if overview_only { &as_of[..4] } else { year };
    tables.push(table(
        connection,
        "Learning by month",
        &[
            ("Month", 0),
            ("Activities", 0),
            ("Known hours", 3),
            ("Missing duration", 0),
        ],
        MONTHLY,
        params![as_of, learning_year],
    )?);
    if overview_only {
        let mut spending = table(
            connection,
            "Spending this year",
            &[
                ("Currency", 0),
                ("Decimal places", 0),
                ("Paid", 0),
                ("Payments", 0),
            ],
            SPENDING,
            params![as_of, learning_year],
        )?;
        for row in &mut spending.rows {
            let scale = row[1]
                .as_deref()
                .ok_or("Missing currency precision.")?
                .parse::<u32>()
                .map_err(|e| e.to_string())?;
            if scale > 4 {
                return Err("Invalid currency precision.".into());
            }
            let minor = row[2]
                .as_deref()
                .ok_or("Missing spending total.")?
                .parse::<i64>()
                .map_err(|e| e.to_string())?;
            row[2] = Some(decimal(minor, scale));
        }
        tables.push(spending);
    } else {
        tables.push(table(
            connection,
            "Learning by type",
            &[
                ("Type", 0),
                ("Activities", 0),
                ("Known hours", 3),
                ("Missing duration", 0),
            ],
            BY_TYPE,
            params![as_of, learning_year],
        )?);
        tables.push(table(
            connection,
            "Declared learning credits by unit",
            &[("Unit", 0), ("Activities", 0), ("Declared credits", 3)],
            DECLARED,
            params![as_of, learning_year],
        )?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learning_and_spending_are_independent_of_claims_and_future_records() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE activities (id TEXT,kind TEXT,status TEXT,completed_on TEXT,hours_milli INTEGER,claimed_credit_unit TEXT,claimed_credit_milli INTEGER);
          INSERT INTO activities VALUES ('a','course','completed','2026-01-01',1250,'CPE',1000),('b','course','completed','2026-01-02',NULL,'CPE',2000),('c','webinar','completed','2026-02-01',0,'PDU',0),('d','course','completed','2026-12-01',9999,'CPE',9000),('e','course','planned','2026-01-03',9999,'CPE',9000),('f','course','completed','2025-01-01',3000,NULL,NULL),('g','course','completed','2026-03-01',NULL,NULL,NULL);
          CREATE TABLE fee_obligations (id TEXT,currency TEXT,exponent INTEGER);
          CREATE TABLE fee_payments (fee_id TEXT,paid_on TEXT,amount_minor INTEGER);
          INSERT INTO fee_obligations VALUES ('a','USD',2),('b','JPY',0),('c','USD',3);
          INSERT INTO fee_payments VALUES ('a','2026-01-01',123),('a','2026-01-02',1),('b','2026-02-01',50),('c','2026-02-01',123),('a','2025-01-01',10000),('a','2026-12-01',10000);").unwrap();
        let mut tables = Vec::new();
        append_learning(&db, &mut tables, "2026-11-27", "2026", false).unwrap();
        assert_eq!(tables[0].rows.len(), 3);
        assert_eq!(tables[0].rows[0][2], None);
        assert_eq!(tables[0].rows[1][2].as_deref(), Some("0"));
        assert_eq!(tables[0].rows[2][2].as_deref(), Some("1.25"));
        assert_eq!(tables[0].rows[2][3].as_deref(), Some("1"));
        assert_eq!(tables[1].rows[0][2].as_deref(), Some("1.25"));
        assert_eq!(tables[2].rows[0][2].as_deref(), Some("3"));
        assert_eq!(tables[2].rows[1][2].as_deref(), Some("0"));
        let mut dashboard = Vec::new();
        append_learning(&db, &mut dashboard, "2026-11-27", "2025", true).unwrap();
        assert_eq!(dashboard[0].rows, tables[0].rows);
        assert_eq!(dashboard[1].rows.len(), 3);
        assert_eq!(dashboard[1].rows[0][2].as_deref(), Some("50"));
        assert_eq!(dashboard[1].rows[1][2].as_deref(), Some("1.24"));
        assert_eq!(dashboard[1].rows[2][2].as_deref(), Some("0.123"));
    }
}
