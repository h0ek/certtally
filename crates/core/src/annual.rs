use crate::domain::civil_date;
use crate::templates::AnnualPeriod;
use serde::Serialize;
use time::{Date, Month};

#[derive(Debug, Serialize)]
pub struct AnnualWindow {
    pub starts_on: String,
    pub ends_on: String,
    pub partial: bool,
    pub accepted_milli: i64,
    pub target_milli: i64,
    pub status: &'static str,
}

#[derive(Debug, Serialize)]
pub struct AnnualReport {
    pub review: Option<&'static str>,
    pub windows: Vec<AnnualWindow>,
}

pub fn annual_report(
    start: &str,
    end: &str,
    as_of: &str,
    period: AnnualPeriod,
    target: Option<i64>,
    accepted: &[(String, i64)],
) -> Result<AnnualReport, String> {
    let parse = |value: &str| civil_date(value).map_err(|error| error.to_string());
    let (start, end, today) = (parse(start)?, parse(end)?, parse(as_of)?);
    if start > end {
        return Err("Invalid renewal period.".into());
    }
    let Some(target) = target else {
        return Ok(AnnualReport {
            review: None,
            windows: vec![],
        });
    };
    if target < 0 {
        return Err("Invalid annual target.".into());
    }
    if matches!(period, AnnualPeriod::Unknown | AnnualPeriod::Custom) {
        return Ok(AnnualReport {
            review: Some("Annual period requires manual review."),
            windows: vec![],
        });
    }
    let credits = accepted
        .iter()
        .map(|(date, amount)| {
            if *amount < 0 {
                return Err("Invalid credit amount.".to_string());
            }
            Ok((parse(date)?, *amount))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut windows = Vec::new();
    let mut cursor = start;
    let mut year_index = 1u32;
    loop {
        if year_index > 1200 {
            return Ok(AnnualReport {
                review: Some("Annual period exceeds supported reporting range."),
                windows: vec![],
            });
        }
        let (natural_start, natural_end) = match period {
            AnnualPeriod::CalendarYear => (
                Date::from_calendar_date(cursor.year(), Month::January, 1)
                    .map_err(|e| e.to_string())?,
                Date::from_calendar_date(cursor.year(), Month::December, 31)
                    .map_err(|e| e.to_string())?,
            ),
            AnnualPeriod::Anniversary => {
                let year = start.year() + year_index as i32;
                let boundary = if year > 9999 {
                    Date::MAX
                } else {
                    start
                        .replace_year(year)
                        .or_else(|_| Date::from_calendar_date(year, Month::February, 28))
                        .map_err(|e| e.to_string())?
                        .previous_day()
                        .ok_or("Invalid anniversary.")?
                };
                (cursor, boundary)
            }
            _ => return Err("Unsupported annual period.".into()),
        };
        let last = natural_end.min(end);
        let partial = cursor != natural_start || last != natural_end;
        let mut total = 0i64;
        for (date, amount) in &credits {
            if *date >= cursor && *date <= last && *date <= today {
                total = total
                    .checked_add(*amount)
                    .filter(|n| *n <= 9_007_199_254_740_991)
                    .ok_or("Credit total exceeds supported precision.")?;
            }
        }
        let status = if partial {
            "review_partial"
        } else if today < cursor {
            "upcoming"
        } else if total >= target {
            "target_met"
        } else if today > last {
            "below_target"
        } else {
            "in_progress"
        };
        windows.push(AnnualWindow {
            starts_on: cursor.to_string(),
            ends_on: last.to_string(),
            partial,
            accepted_milli: total,
            target_milli: target,
            status,
        });
        if last == end {
            break;
        }
        cursor = last.next_day().ok_or("Invalid annual boundary.")?;
        year_index += 1;
    }
    Ok(AnnualReport {
        review: None,
        windows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_years_keep_partial_periods_for_review() {
        let credits = vec![
            ("2024-12-31".into(), 2000),
            ("2025-01-01".into(), 3000),
            ("2025-12-31".into(), 9000),
        ];
        let report = annual_report(
            "2024-06-01",
            "2026-05-31",
            "2025-06-01",
            AnnualPeriod::CalendarYear,
            Some(5000),
            &credits,
        )
        .unwrap();
        assert_eq!(report.windows.len(), 3);
        assert_eq!(report.windows[0].status, "review_partial");
        assert_eq!(report.windows[0].accepted_milli, 2000);
        assert_eq!(report.windows[1].accepted_milli, 3000);
        assert_eq!(report.windows[1].status, "in_progress");
        assert!(report.windows[2].partial);
    }

    #[test]
    fn anniversary_boundaries_are_contiguous_and_anchored() {
        let report = annual_report(
            "2024-02-29",
            "2028-02-28",
            "2028-03-01",
            AnnualPeriod::Anniversary,
            Some(1000),
            &[],
        )
        .unwrap();
        assert_eq!(report.windows.len(), 4);
        assert_eq!(report.windows[0].ends_on, "2025-02-27");
        assert_eq!(report.windows[1].starts_on, "2025-02-28");
        assert_eq!(report.windows[3].ends_on, "2028-02-28");
        assert_eq!(report.windows[0].status, "below_target");
    }

    #[test]
    fn unknown_and_custom_are_not_assumed() {
        let report = annual_report(
            "2024-01-01",
            "2026-12-31",
            "2025-01-01",
            AnnualPeriod::Custom,
            Some(0),
            &[],
        )
        .unwrap();
        assert!(report.review.is_some());
        assert!(report.windows.is_empty());
    }
}
