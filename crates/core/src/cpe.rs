use crate::domain::{civil_date, DateRange, Quantity};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CreditSource {
    Official,
    Declared,
    ReviewRequired,
}

pub struct ActivityCredit<'a> {
    pub status: &'a str,
    pub completed_on: Option<&'a str>,
    pub archived: bool,
    pub official: Option<(i64, &'a str)>,
    pub declared: Option<(i64, &'a str)>,
}

pub struct CreditWindow {
    range: DateRange,
    as_of: time::Date,
}

impl CreditWindow {
    pub fn new(start: &str, end: &str, as_of: &str) -> Result<Self, String> {
        let parse = |value: &str| civil_date(value).map_err(|error| error.to_string());
        Ok(Self {
            range: DateRange::new(parse(start)?, parse(end)?).map_err(|error| error.to_string())?,
            as_of: parse(as_of)?,
        })
    }

    pub fn candidate(
        &self,
        activity: &ActivityCredit<'_>,
        unit: Option<&str>,
    ) -> Option<(CreditSource, Option<i64>)> {
        if activity.status != "completed" || activity.archived {
            return None;
        }
        let date = civil_date(activity.completed_on?).ok()?;
        if !self.range.contains(date) || date > self.as_of {
            return None;
        }
        let Some(unit) = unit else {
            return Some((CreditSource::ReviewRequired, None));
        };
        for (credit, source) in [
            (activity.official, CreditSource::Official),
            (activity.declared, CreditSource::Declared),
        ] {
            if let Some((amount, _)) = credit.filter(|(amount, credit_unit)| {
                credit_unit.eq_ignore_ascii_case(unit) && Quantity::from_milliunits(*amount).is_ok()
            }) {
                return Some((source, Some(amount)));
            }
        }
        Some((CreditSource::ReviewRequired, None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window() -> CreditWindow {
        CreditWindow::new("2024-01-01", "2025-12-31", "2025-06-01").unwrap()
    }

    fn activity() -> ActivityCredit<'static> {
        ActivityCredit {
            status: "completed",
            completed_on: Some("2024-01-01"),
            archived: false,
            official: Some((0, "CPE")),
            declared: Some((2500, "CPE")),
        }
    }

    #[test]
    fn inclusive_bounds_and_future_exclusion() {
        let mut a = activity();
        assert_eq!(
            window().candidate(&a, Some("CPE")),
            Some((CreditSource::Official, Some(0)))
        );
        for date in ["2023-12-31", "2025-06-02", "2026-01-01", "2024-02-30"] {
            a.completed_on = Some(date);
            assert_eq!(window().candidate(&a, Some("CPE")), None);
        }
        a.completed_on = Some("2025-06-01");
        assert!(window().candidate(&a, Some("CPE")).is_some());
        a.completed_on = None;
        assert_eq!(window().candidate(&a, Some("CPE")), None);
        a.completed_on = Some("2025-12-31");
        let later = CreditWindow::new("2024-01-01", "2025-12-31", "2026-01-01").unwrap();
        assert!(later.candidate(&a, Some("CPE")).is_some());
    }

    #[test]
    fn excludes_incomplete_and_archived() {
        let mut a = activity();
        a.status = "planned";
        assert_eq!(window().candidate(&a, Some("CPE")), None);
        a.status = "unknown";
        assert_eq!(window().candidate(&a, Some("CPE")), None);
        a.status = "completed";
        a.archived = true;
        assert_eq!(window().candidate(&a, Some("CPE")), None);
    }

    #[test]
    fn preserves_zero_and_requires_explicit_matching_unit() {
        let mut a = activity();
        assert_eq!(
            window().candidate(&a, Some("cpe")),
            Some((CreditSource::Official, Some(0)))
        );
        a.official = Some((5000, "CEU"));
        assert_eq!(
            window().candidate(&a, Some("CPE")),
            Some((CreditSource::Declared, Some(2500)))
        );
        assert_eq!(
            window().candidate(&a, Some("ECE")),
            Some((CreditSource::ReviewRequired, None))
        );
        assert_eq!(
            window().candidate(&a, None),
            Some((CreditSource::ReviewRequired, None))
        );
        a.official = None;
        a.declared = None;
        assert_eq!(
            window().candidate(&a, Some("CPE")),
            Some((CreditSource::ReviewRequired, None))
        );
    }

    #[test]
    fn rejects_invalid_window() {
        assert!(CreditWindow::new("2025-01-01", "2024-01-01", "2025-01-01").is_err());
        assert!(CreditWindow::new("2024-01-01", "2025-01-01", "2025-02-29").is_err());
    }
}
