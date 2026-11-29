use crate::{maintenance::stage_workspace, WorkspaceSummary};
use certtally_core::{
    domain::civil_date,
    templates::{TemplateData, TemplatePack, SCHEMA_VERSION},
};
use rusqlite::params;
use std::path::Path;

pub fn create_demo(root: &Path, as_of: &str) -> Result<WorkspaceSummary, String> {
    civil_date(as_of).map_err(|e| e.to_string())?;
    if !("0100-01-01"..="9997-12-31").contains(&as_of) {
        return Err("Demo date outside supported range.".into());
    }
    stage_workspace(root, "Demo (fictional)", |workspace| {
        let mut pack: TemplatePack = serde_json::from_slice(include_bytes!(
            "../../../templates/examples/example-pack.json"
        ))
        .map_err(|e| e.to_string())?;
        pack.schema_version = SCHEMA_VERSION;
        pack.validate().map_err(|e| e.to_string())?;
        let template = pack
            .templates
            .into_iter()
            .find(|t| matches!(&t.data, TemplateData::Certification { .. }))
            .ok_or("Missing demo template.")?;
        let payload = serde_json::to_string(&template).map_err(|e| e.to_string())?;
        let tx = workspace
            .connection
            .transaction()
            .map_err(|e| e.to_string())?;
        tx.execute("CREATE TEMP TABLE demo_day(today TEXT NOT NULL)", [])
            .map_err(|e| e.to_string())?;
        tx.execute("INSERT INTO demo_day VALUES (?1)", [as_of])
            .map_err(|e| e.to_string())?;
        tx.execute_batch(include_str!("demo.sql"))
            .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO certification_template_snapshots VALUES ('demo-cert-a',?1,?2,?3)",
            params![template.id, template.revision, payload],
        )
        .map_err(|e| e.to_string())?;
        for id in ["demo-cycle-old", "demo-cycle-current"] {
            tx.execute(
                "INSERT INTO cycle_template_snapshots VALUES (?1,?2,?3,?4)",
                params![id, template.id, template.revision, payload],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.execute_batch("INSERT INTO fee_obligations(id,title,due_on,amount_minor,currency,exponent,waived)
            SELECT 'demo-fee-waived','Example waived fee',today,3500,'USD',2,1 FROM demo_day;
            INSERT INTO fee_certifications VALUES ('demo-fee-waived','demo-cert-d');
            UPDATE cpe_claims SET amount_milli=7500,last_change_reason='Fictional adjustment of the rejected claim' WHERE id='claim-demo-a4';")
            .map_err(|e| e.to_string())?;
        tx.execute("DROP TABLE demo_day", [])
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        let folder = tempfile::tempdir().map_err(|e| e.to_string())?;
        for (kind, id, label, ty) in [
            (
                "certification",
                "demo-cert-a",
                "Example certificate",
                "certificate",
            ),
            ("activity", "demo-a1", "Example completion", "completion"),
            ("activity", "demo-a1", "Example badge", "badge"),
            ("activity", "demo-a1", "Example attendance", "attendance"),
            ("fee", "demo-fee-paid", "Example payment receipt", "payment"),
        ] {
            let path = folder.path().join(format!("{label}.txt"));
            std::fs::write(&path,format!("CERTTALLY DEMO — FICTIONAL DATA\n{label}\nNot an authentic credential or proof.\n")).map_err(|e|e.to_string())?;
            let evidence = workspace.attach_evidence(kind, id, &path)?;
            workspace.update_evidence(&evidence.id, label, ty, None)?;
        }
        workspace.mark_demo().map_err(|error| error.to_string())?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Workspace;
    #[test]
    fn demo_is_fictional_isolated_and_repeatable() {
        let root = tempfile::tempdir().unwrap();
        let personal = Workspace::open_default(root.path()).unwrap();
        let first = create_demo(root.path(), "2026-11-26").unwrap();
        let second = create_demo(root.path(), "2026-11-26").unwrap();
        assert_ne!(first.id, second.id);
        assert!(personal.certifications().unwrap().is_empty());
        let workspace = Workspace::open_existing(root.path(), &first.id).unwrap();
        assert_eq!(workspace.certifications().unwrap().len(), 5);
        assert_eq!(workspace.activities().unwrap().len(), 13);
        assert!(workspace
            .fees(Some("demo-cert-d"))
            .unwrap()
            .iter()
            .any(|f| f.fee.waived));
        let corrected: i64 = workspace.connection.query_row("SELECT count(*) FROM claim_history WHERE claim_id='claim-demo-a4' AND action='corrected'",[],|r|r.get(0)).unwrap();
        assert_eq!(corrected, 1);
        let report = workspace
            .report_snapshot("2026-11-26", None, false)
            .unwrap();
        let progress = report
            .tables
            .iter()
            .find(|t| t.name == "Current renewal progress")
            .unwrap();
        assert_eq!(progress.rows[0][3].as_deref(), Some("12"));
        assert_eq!(
            workspace
                .evidence_list("activity", "demo-a1")
                .unwrap()
                .len(),
            3
        );
        assert!(workspace.renewal_cycles("demo-cert-a").unwrap()[0]
            .template
            .is_some());
    }
}
