use crate::{
    evidence::{all_evidence, read_regular, save_new, MAX_EVIDENCE},
    Workspace,
};
use serde::Serialize;
use std::{
    collections::{BTreeSet, HashSet},
    fs,
    io::{ErrorKind, Write},
    path::Path,
};

#[derive(Debug, Serialize)]
pub struct OrphanReview {
    pub count: usize,
    pub names: Vec<String>,
    pub nonregular_count: usize,
}

impl Workspace {
    pub fn recover_evidence(&self, id: &str, source: &Path) -> Result<bool, String> {
        let item = self.evidence_get(id)?;
        let directory = self.evidence_directory(id)?;
        let target = directory.join(item.stored_name()?);
        let bytes = read_regular(source, MAX_EVIDENCE)?;
        item.check(&bytes)?;
        match fs::symlink_metadata(&target) {
            Err(error) if error.kind() == ErrorKind::NotFound => save_new(&target, &bytes)?,
            Err(error) => return Err(error.to_string()),
            Ok(metadata) => {
                if !metadata.file_type().is_file() {
                    return Err(
                        "Stored evidence is not a regular file. Review the folder manually.".into(),
                    );
                }
                if metadata.len() == item.size_bytes
                    && item.check(&read_regular(&target, MAX_EVIDENCE)?).is_ok()
                {
                    return Ok(false);
                }
                let mut staged = tempfile::NamedTempFile::new_in(&directory)
                    .map_err(|error| error.to_string())?;
                staged
                    .write_all(&bytes)
                    .and_then(|()| staged.as_file().sync_all())
                    .map_err(|error| error.to_string())?;
                if !fs::symlink_metadata(&target)
                    .map_err(|error| error.to_string())?
                    .file_type()
                    .is_file()
                {
                    return Err("Stored evidence changed during recovery.".into());
                }
                staged.persist(&target).map_err(|error| error.to_string())?;
            }
        }
        self.verified_evidence(id)?;
        Ok(true)
    }

    pub fn review_orphan_evidence(&self) -> Result<OrphanReview, String> {
        let directory = self.directory.join("evidence");
        crate::workspaces::directory_is_real(&directory).map_err(|error| error.to_string())?;
        let expected = all_evidence(&self.connection)?
            .iter()
            .map(|item| item.stored_name())
            .collect::<Result<HashSet<_>, _>>()?;
        let mut count = 0;
        let mut nonregular_count = 0;
        let mut names = BTreeSet::new();
        for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            if !entry
                .file_type()
                .map_err(|error| error.to_string())?
                .is_file()
            {
                nonregular_count += 1;
                continue;
            }
            let name = entry.file_name();
            if name.to_str().is_some_and(|name| expected.contains(name)) {
                continue;
            }
            count += 1;
            names.insert(name);
            if names.len() > 100 {
                let _ = names.pop_last();
            }
        }
        Ok(OrphanReview {
            count,
            names: names
                .into_iter()
                .map(|name| name.to_string_lossy().into_owned())
                .collect(),
            nonregular_count,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_preserves_identity_and_rejects_nonmatching_bytes() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        workspace
            .connection
            .execute(
                "INSERT INTO certifications(id,title,kind) VALUES('c','Example','lifetime')",
                [],
            )
            .unwrap();
        let source = root.path().join("original.txt");
        fs::write(&source, b"original proof").unwrap();
        let item = workspace
            .attach_evidence_with_type("certification", "c", &source, "badge")
            .unwrap();
        workspace
            .update_evidence_details(
                &item.id,
                "Badge",
                "badge",
                Some("original note"),
                Some("https://example.org/badge"),
            )
            .unwrap();
        let stored = workspace
            .evidence_directory(&item.id)
            .unwrap()
            .join(item.stored_name().unwrap());
        assert!(!workspace.recover_evidence(&item.id, &source).unwrap());
        fs::remove_file(&stored).unwrap();
        let wrong = root.path().join("wrong.txt");
        fs::write(&wrong, b"wrong content!").unwrap();
        assert!(workspace.recover_evidence(&item.id, &wrong).is_err());
        assert!(!stored.exists());
        assert!(workspace.recover_evidence(&item.id, &source).unwrap());
        fs::write(&stored, b"corrupt").unwrap();
        assert!(workspace.recover_evidence(&item.id, &wrong).is_err());
        assert_eq!(fs::read(&stored).unwrap(), b"corrupt");
        assert!(workspace.recover_evidence(&item.id, &source).unwrap());
        let (after, _, bytes) = workspace.verified_evidence(&item.id).unwrap();
        assert_eq!(bytes, b"original proof");
        assert_eq!(after.sha256, item.sha256);
        assert_eq!(after.label, "Badge");
        assert_eq!(
            after.verification_url.as_deref(),
            Some("https://example.org/badge")
        );
        assert_eq!(after.notes.as_deref(), Some("original note"));
        let other = Workspace::create(root.path(), "Other").unwrap();
        let other = Workspace::open_existing(root.path(), &other.id).unwrap();
        assert!(other.recover_evidence(&item.id, &source).is_err());
        let backup = root.path().join("recovered.zip");
        workspace.create_backup(&backup).unwrap();
    }

    #[test]
    fn orphan_review_is_read_only_and_bounded() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        workspace
            .connection
            .execute(
                "INSERT INTO certifications(id,title,kind) VALUES('c','Example','lifetime')",
                [],
            )
            .unwrap();
        let source = root.path().join("proof.txt");
        fs::write(&source, b"proof").unwrap();
        let item = workspace
            .attach_evidence("certification", "c", &source)
            .unwrap();
        let directory = workspace.evidence_directory(&item.id).unwrap();
        for index in 0..105 {
            fs::write(directory.join(format!("unlinked-{index:03}.txt")), b"keep").unwrap();
        }
        fs::create_dir(directory.join("unexpected-directory")).unwrap();
        let review = workspace.review_orphan_evidence().unwrap();
        assert_eq!(review.count, 105);
        assert_eq!(review.names.len(), 100);
        assert_eq!(review.names[0], "unlinked-000.txt");
        assert_eq!(review.nonregular_count, 1);
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 107);
        assert!(workspace.verified_evidence(&item.id).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn recovery_rejects_symlink_source_and_destination() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Workspace::open_default(root.path()).unwrap();
        workspace
            .connection
            .execute(
                "INSERT INTO certifications(id,title,kind) VALUES('c','Example','lifetime')",
                [],
            )
            .unwrap();
        let source = root.path().join("proof.txt");
        fs::write(&source, b"proof").unwrap();
        let item = workspace
            .attach_evidence("certification", "c", &source)
            .unwrap();
        let stored = workspace
            .evidence_directory(&item.id)
            .unwrap()
            .join(item.stored_name().unwrap());
        let link = root.path().join("link.txt");
        std::os::unix::fs::symlink(&source, &link).unwrap();
        assert!(workspace.recover_evidence(&item.id, &link).is_err());
        fs::remove_file(&stored).unwrap();
        std::os::unix::fs::symlink(&source, &stored).unwrap();
        assert!(workspace.recover_evidence(&item.id, &source).is_err());
        assert_eq!(fs::read(&source).unwrap(), b"proof");
        assert!(fs::symlink_metadata(&stored)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(
            workspace.review_orphan_evidence().unwrap().nonregular_count,
            1
        );
    }
}
