CREATE TABLE cycle_template_snapshots (
    cycle_id TEXT PRIMARY KEY REFERENCES renewal_cycles(id) ON DELETE RESTRICT,
    template_id TEXT NOT NULL CHECK (length(template_id) BETWEEN 3 AND 120),
    template_revision INTEGER NOT NULL CHECK (template_revision BETWEEN 1 AND 4294967295),
    payload TEXT NOT NULL CHECK (length(CAST(payload AS BLOB)) BETWEEN 1 AND 2097152)
) STRICT;

CREATE TRIGGER immutable_cycle_template_snapshot
BEFORE UPDATE ON cycle_template_snapshots
BEGIN
    SELECT RAISE(ABORT, 'Cycle template snapshots are immutable');
END;

CREATE TRIGGER protect_certification_cycle_dates
BEFORE UPDATE OF issued_on, expires_on ON certifications
BEGIN
    SELECT RAISE(ABORT, 'Issue date cannot follow renewal history')
    WHERE NEW.issued_on IS NOT NULL AND EXISTS (
        SELECT 1 FROM renewal_cycles WHERE certification_id = OLD.id AND starts_on < NEW.issued_on
    );
    SELECT RAISE(ABORT, 'Expiry must include recorded renewal history')
    WHERE NEW.expires_on IS NOT NULL AND EXISTS (
        SELECT 1 FROM renewal_cycles WHERE certification_id = OLD.id AND ends_on > NEW.expires_on
    );
    SELECT RAISE(ABORT, 'Use renewal history to change current expiry')
    WHERE EXISTS (
        SELECT 1 FROM renewal_cycles WHERE certification_id = OLD.id AND status = 'recorded'
            AND ends_on IS NOT NEW.expires_on
    );
END;
