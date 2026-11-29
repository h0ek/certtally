use crate::Workspace;
use serde::Serialize;
use std::path::PathBuf;

#[derive(Debug, Serialize)]
pub struct AttachmentBatch {
    pub attached: usize,
    pub errors: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct EvidenceReview {
    pub id: String,
    pub label: String,
    pub owner: String,
    pub status: &'static str,
    pub detail: String,
}

#[derive(Debug, Serialize)]
pub struct ReviewPage {
    pub rows: Vec<EvidenceReview>,
    pub next_offset: Option<u32>,
}

impl Workspace {
    pub fn attach_evidence_batch(
        &self,
        kind: &str,
        id: &str,
        paths: &[PathBuf],
    ) -> Result<AttachmentBatch, String> {
        self.attach_evidence_batch_with_type(
            kind,
            id,
            paths,
            if kind == "fee" { "payment" } else { "other" },
        )
    }

    pub fn attach_evidence_batch_with_type(
        &self,
        kind: &str,
        id: &str,
        paths: &[PathBuf],
        evidence_type: &str,
    ) -> Result<AttachmentBatch, String> {
        if paths.len() > 25 {
            return Err("Select no more than 25 files at a time.".into());
        }
        let mut result = AttachmentBatch {
            attached: 0,
            errors: Vec::new(),
        };
        let mut seen = std::collections::HashSet::new();
        for path in paths {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if !seen.insert(path) {
                continue;
            }
            match self.attach_evidence_with_type(kind, id, path, evidence_type) {
                Ok(_) => result.attached += 1,
                Err(error) => result.errors.push(format!("{name}: {error}")),
            }
        }
        Ok(result)
    }

    pub fn evidence_directory(&self, id: &str) -> Result<PathBuf, String> {
        self.evidence_get(id)?;
        let directory = self.directory.join("evidence");
        crate::workspaces::directory_is_real(&directory).map_err(|error| error.to_string())?;
        Ok(directory)
    }

    pub fn review_evidence(&self, offset: u32) -> Result<ReviewPage, String> {
        const PAGE: usize = 25;
        let mut statement = self.connection.prepare("SELECT e.id,e.label,CASE WHEN e.certification_id IS NOT NULL THEN 'Certification: ' || c.title WHEN e.activity_id IS NOT NULL THEN 'Activity: ' || a.title ELSE 'Fee: ' || f.title END FROM evidence_files e LEFT JOIN certifications c ON c.id=e.certification_id LEFT JOIN activities a ON a.id=e.activity_id LEFT JOIN fee_obligations f ON f.id=e.fee_id ORDER BY e.id LIMIT 26 OFFSET ?1").map_err(|error| error.to_string())?;
        let items = statement
            .query_map([offset], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|error| error.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?;
        let next_offset = if items.len() > PAGE {
            Some(
                offset
                    .checked_add(PAGE as u32)
                    .ok_or("Review offset too large.")?,
            )
        } else {
            None
        };
        let mut rows = Vec::new();
        for (id, label, owner) in items.into_iter().take(PAGE) {
            let (status, detail) = match self.verified_evidence(&id) {
                Ok(_) => ("verified", "SHA-256 and size match.".to_owned()),
                Err(error) => ("needs review", error),
            };
            rows.push(EvidenceReview {
                id,
                label,
                owner,
                status,
                detail,
            });
        }
        Ok(ReviewPage { rows, next_offset })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn batch_reports_partial_success_and_audit_detects_changed_files() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        workspace
            .connection
            .execute(
                "INSERT INTO certifications(id,title,kind) VALUES('c','Example','lifetime')",
                [],
            )
            .unwrap();
        let first = root.path().join("first.txt");
        fs::write(&first, b"sample proof").unwrap();
        let result = workspace
            .attach_evidence_batch(
                "certification",
                "c",
                &[
                    first.clone(),
                    root.path().join("missing.txt"),
                    first.clone(),
                ],
            )
            .unwrap();
        assert_eq!(result.attached, 1);
        assert_eq!(result.errors.len(), 1);
        let report = workspace.review_evidence(0).unwrap();
        assert_eq!(report.rows.len(), 1);
        assert_eq!(report.rows[0].status, "verified");
        assert_eq!(report.rows[0].owner, "Certification: Example");
        assert!(report.next_offset.is_none());
        let item = workspace.evidence_get(&report.rows[0].id).unwrap();
        let stored = workspace
            .evidence_directory(&item.id)
            .unwrap()
            .join(item.stored_name().unwrap());
        fs::write(stored, b"altered").unwrap();
        assert_eq!(
            workspace.review_evidence(0).unwrap().rows[0].status,
            "needs review"
        );
        assert_eq!(fs::read(first).unwrap(), b"sample proof");
        assert!(workspace.evidence_directory("missing").is_err());
        let too_many: [PathBuf; 26] = std::array::from_fn(|_| PathBuf::new());
        assert!(workspace
            .attach_evidence_batch("certification", "c", &too_many)
            .is_err());
    }
}
