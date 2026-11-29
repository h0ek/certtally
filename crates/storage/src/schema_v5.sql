CREATE TABLE cpe_claims (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    cycle_id TEXT NOT NULL REFERENCES renewal_cycles(id) ON DELETE RESTRICT,
    activity_id TEXT NOT NULL REFERENCES activities(id) ON DELETE RESTRICT,
    activity_title TEXT NOT NULL CHECK (length(trim(activity_title)) BETWEEN 1 AND 120),
    completed_on TEXT NOT NULL CHECK (length(completed_on) = 10 AND completed_on >= '0001-01-01' AND date(completed_on, '+0 days') IS completed_on),
    amount_milli INTEGER NOT NULL CHECK (amount_milli BETWEEN 0 AND 9007199254740991),
    unit TEXT NOT NULL CHECK (length(trim(unit)) BETWEEN 1 AND 120),
    status TEXT NOT NULL CHECK (status IN ('suggested','submitted','accepted','rejected','excluded')),
    UNIQUE (cycle_id, activity_id)
) STRICT;

CREATE TRIGGER cpe_claim_snapshot_immutable
BEFORE UPDATE ON cpe_claims
WHEN OLD.id IS NOT NEW.id OR OLD.cycle_id IS NOT NEW.cycle_id
    OR OLD.activity_id IS NOT NEW.activity_id OR OLD.activity_title IS NOT NEW.activity_title
    OR OLD.completed_on IS NOT NEW.completed_on OR OLD.amount_milli IS NOT NEW.amount_milli
    OR OLD.unit IS NOT NEW.unit
BEGIN
    SELECT RAISE(ABORT, 'Claim snapshot is immutable');
END;

CREATE TRIGGER cpe_claim_insert_scope
BEFORE INSERT ON cpe_claims
BEGIN
    SELECT RAISE(ABORT, 'Activity is not eligible for manual review in this cycle')
    WHERE NOT EXISTS (
        SELECT 1 FROM renewal_cycles r
        JOIN activities a ON a.id = NEW.activity_id
        JOIN program_versions p ON p.id = r.program_version_id
        WHERE r.id = NEW.cycle_id AND r.status <> 'superseded'
            AND a.archived = 0 AND a.status = 'completed'
            AND a.title = NEW.activity_title AND a.completed_on = NEW.completed_on
            AND a.completed_on BETWEEN r.starts_on AND r.ends_on
            AND p.credit_unit = NEW.unit
    );
END;
