use super::{table, ReportTable};
use crate::Workspace;
use rusqlite::Connection;

pub(super) fn readiness_table(
    workspace: &Workspace,
    connection: &Connection,
    as_of: &str,
) -> Result<ReportTable, String> {
    let mut result = table(
        connection,
        "Renewal readiness",
        &[
            ("Certification", 0),
            ("Provider", 0),
            ("Certification ID", 0),
            ("Cycle ID", 0),
            ("Cycle end", 0),
            ("Unit", 0),
            ("Accepted", 3),
            ("Target", 3),
            ("Credit check", 0),
            ("Annual check", 0),
            ("Category check", 0),
            ("Required proof records missing", 0),
            ("Fee check", 0),
            ("Due open fees", 0),
            ("Undated open fees", 0),
            ("Future open fees", 0),
            ("Confirmed routes", 0),
            ("Pending claims", 0),
        ],
        include_str!("readiness.sql"),
        [as_of],
    )?;
    if result.rows.len() > 5000 {
        return Err("Too many renewable certifications for a consolidated report.".into());
    }
    for row in &mut result.rows {
        let Some(certification) = row[2].as_deref() else {
            return Err("Missing certification identity.".into());
        };
        let Some(cycle) = row[3].as_deref() else {
            row[9] = Some("No current cycle".into());
            row[10] = Some("No current cycle".into());
            continue;
        };
        let (annual, categories) = match workspace.requirements_report(certification, cycle, as_of)
        {
            Ok(report) => {
                let annual = if report.annual.review.is_some()
                    || report
                        .annual
                        .windows
                        .iter()
                        .any(|w| w.partial && w.starts_on.as_str() <= as_of)
                {
                    "Annual rules need review"
                } else if report
                    .annual
                    .windows
                    .iter()
                    .any(|w| w.status == "below_target")
                {
                    "Past annual target missed"
                } else if report
                    .annual
                    .windows
                    .iter()
                    .any(|w| w.status == "in_progress")
                {
                    "Current annual target incomplete"
                } else if report.annual.windows.is_empty() {
                    "No annual target recorded"
                } else {
                    "Recorded annual targets to date met"
                };
                let categories = if !report.cross_credential_excess.is_empty() {
                    "Cross-certification limit exceeded"
                } else if report.caps.iter().any(|cap| cap.excess_milli > 0) {
                    "Recorded category limit exceeded"
                } else if let Some(group) = &report.group_progress {
                    let eco = report
                        .provider_reference
                        .as_ref()
                        .is_some_and(|p| p.template_id.starts_with("isaca."));
                    match group.status {
                        "recorded_group_targets_met" if eco => "Recorded ISACA ECO targets met",
                        "classification_needed" if eco => "ISACA ECO classification needed",
                        _ if eco => "ISACA ECO targets incomplete",
                        "recorded_group_targets_met" => "Recorded ISC2 group targets met",
                        "classification_needed" => "ISC2 group classification needed",
                        _ => "ISC2 group targets incomplete",
                    }
                } else if report.provider_reference.is_some() {
                    "Issuer category and cross-certification rules need review"
                } else if report.caps.is_empty() {
                    "No category limits recorded"
                } else if report.unclassified_accepted_milli > 0 {
                    "Unclassified accepted credits"
                } else {
                    "Recorded category limits respected"
                };
                (annual, categories)
            }
            Err(_) => (
                "Could not evaluate annual rules",
                "Could not evaluate category limits",
            ),
        };
        row[9] = Some(annual.into());
        row[10] = Some(categories.into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_readiness_separates_credits_fees_and_missing_proof() {
        let root = tempfile::tempdir().unwrap();
        let demo = crate::demo::create_demo(root.path(), "2026-11-26").unwrap();
        let workspace = Workspace::open_existing(root.path(), &demo.id).unwrap();
        let report = readiness_table(&workspace, &workspace.connection, "2026-11-26").unwrap();
        assert_eq!(report.rows.len(), 1);
        let row = &report.rows[0];
        assert_eq!(row[6].as_deref(), Some("12"));
        assert_eq!(row[8].as_deref(), Some("Below target"));
        assert_eq!(row[11].as_deref(), Some("0"));
        assert_eq!(row[12].as_deref(), Some("Due fees need review"));
        assert_eq!(row[13].as_deref(), Some("1"));
        assert_eq!(row[15].as_deref(), Some("2"));
        assert_eq!(row[16].as_deref(), Some("0"));
        assert_eq!(row[17].as_deref(), Some("2"));
        let expired = readiness_table(&workspace, &workspace.connection, "2027-12-01").unwrap();
        assert_eq!(expired.rows[0][8].as_deref(), Some("No current cycle"));
        assert_eq!(expired.rows[0][6], None);
        assert_eq!(expired.rows[0][11], None);
    }

    #[test]
    fn empty_workspace_has_no_readiness_rows() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        let report = readiness_table(&workspace, &workspace.connection, "2026-11-26").unwrap();
        assert!(report.rows.is_empty());
    }
}
