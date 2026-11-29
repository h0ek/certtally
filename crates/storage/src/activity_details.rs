use crate::{ActivityRecord, Workspace};
use certtally_core::domain::civil_date;

pub(crate) fn validate_activity(record: &ActivityRecord) -> Result<(), String> {
    for (field, max) in [
        (Some(record.title.as_str()), 120),
        (record.provider.as_deref(), 120),
        (record.instructor.as_deref(), 512),
        (record.location.as_deref(), 512),
        (record.delivery_mode.as_deref(), 120),
        (record.reference.as_deref(), 512),
        (record.url.as_deref(), 2048),
        (record.official_credit_unit.as_deref(), 120),
        (record.claimed_credit_unit.as_deref(), 120),
    ] {
        if field.is_some_and(|s| {
            s.trim().is_empty() || s.chars().count() > max || s.chars().any(char::is_control)
        }) {
            return Err("Invalid activity text field.".into());
        }
    }
    if record.notes.as_deref().is_some_and(|s| {
        s.chars().count() > 20_000
            || s.chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    }) {
        return Err("Invalid activity notes.".into());
    }
    let start = record
        .started_on
        .as_deref()
        .map(civil_date)
        .transpose()
        .map_err(|e| e.to_string())?;
    let end = record
        .completed_on
        .as_deref()
        .map(civil_date)
        .transpose()
        .map_err(|e| e.to_string())?;
    if start.zip(end).is_some_and(|(start, end)| end < start) {
        return Err("Completion must not precede the start date.".into());
    }
    if record.status == "planned" && end.is_some() {
        return Err("A planned activity cannot have an actual completion date.".into());
    }
    for value in [
        record.hours_milli,
        record.official_credit_milli,
        record.claimed_credit_milli,
    ]
    .into_iter()
    .flatten()
    {
        if !(0..=1_000_000_000_000).contains(&value) {
            return Err("Activity quantity outside the supported range.".into());
        }
    }
    for (amount, unit) in [
        (record.official_credit_milli, &record.official_credit_unit),
        (record.claimed_credit_milli, &record.claimed_credit_unit),
    ] {
        if amount.is_some() != unit.is_some() {
            return Err("Enter both a credit amount and its unit, or leave both blank.".into());
        }
    }
    Ok(())
}

impl Workspace {
    pub fn create_activity_checked(
        &self,
        record: ActivityRecord,
    ) -> Result<ActivityRecord, String> {
        validate_activity(&record)?;
        self.create_activity(record).map_err(|e| e.to_string())
    }

    pub fn update_activity_checked(&self, record: &ActivityRecord) -> Result<(), String> {
        validate_activity(record)?;
        if !self.update_activity(record).map_err(|e| e.to_string())? {
            return Err("Activity no longer exists.".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> ActivityRecord {
        ActivityRecord {
            title: "Example course".into(),
            kind: "course".into(),
            status: "completed".into(),
            completed_on: Some("2025-02-28".into()),
            ..Default::default()
        }
    }

    #[test]
    fn checked_activity_roundtrip_preserves_explicit_zero() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        let mut record = input();
        record.hours_milli = Some(1250);
        record.official_credit_milli = Some(0);
        record.official_credit_unit = Some("CPE".into());
        let mut saved = workspace.create_activity_checked(record).unwrap();
        saved.archived = true;
        workspace.update_activity_checked(&saved).unwrap();
        assert_eq!(workspace.activity(&saved.id).unwrap(), Some(saved.clone()));
        assert!(workspace.delete_activity(&saved.id).unwrap());
        assert!(workspace.update_activity_checked(&saved).is_err());
    }

    #[test]
    fn rejects_invalid_dates_quantities_and_units() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        let mut record = input();
        record.completed_on = Some("2025-02-30".into());
        assert!(workspace.create_activity_checked(record).is_err());
        let mut record = input();
        record.status = "planned".into();
        assert!(workspace.create_activity_checked(record).is_err());
        let mut record = input();
        record.hours_milli = Some(-1);
        assert!(workspace.create_activity_checked(record).is_err());
        let mut record = input();
        record.official_credit_milli = Some(0);
        assert!(workspace.create_activity_checked(record).is_err());
        assert!(workspace.activities().unwrap().is_empty());
    }
}
