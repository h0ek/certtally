CREATE TABLE certification_template_snapshots (
    certification_id TEXT PRIMARY KEY REFERENCES certifications(id) ON DELETE CASCADE,
    template_id TEXT NOT NULL CHECK (length(template_id) BETWEEN 3 AND 120),
    template_revision INTEGER NOT NULL CHECK (template_revision BETWEEN 1 AND 4294967295),
    payload TEXT NOT NULL CHECK (length(CAST(payload AS BLOB)) BETWEEN 1 AND 2097152)
) STRICT;

CREATE TRIGGER immutable_certification_template_snapshot
BEFORE UPDATE ON certification_template_snapshots
BEGIN
    SELECT RAISE(ABORT, 'Certification template snapshots are immutable');
END;
