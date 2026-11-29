CREATE TABLE cycle_corrections (
    sequence INTEGER PRIMARY KEY,
    cycle_id TEXT NOT NULL REFERENCES renewal_cycles(id) ON DELETE RESTRICT,
    previous_starts_on TEXT NOT NULL,
    previous_ends_on TEXT NOT NULL,
    starts_on TEXT NOT NULL,
    ends_on TEXT NOT NULL,
    reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 1 AND 2000),
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    CHECK(previous_starts_on <> starts_on OR previous_ends_on <> ends_on)
) STRICT;
CREATE TRIGGER cycle_correction_immutable_update BEFORE UPDATE ON cycle_corrections
BEGIN SELECT RAISE(ABORT,'Cycle correction history is immutable'); END;
CREATE TRIGGER cycle_correction_immutable_delete BEFORE DELETE ON cycle_corrections
BEGIN SELECT RAISE(ABORT,'Cycle correction history is immutable'); END;
CREATE TRIGGER guard_cycle_date_correction BEFORE UPDATE OF starts_on,ends_on ON renewal_cycles
WHEN OLD.starts_on IS NOT NEW.starts_on OR OLD.ends_on IS NOT NEW.ends_on
BEGIN
    SELECT RAISE(ABORT,'Cycle correction requires an audit entry') WHERE NOT EXISTS (
        SELECT 1 FROM cycle_corrections WHERE sequence=(SELECT max(sequence) FROM cycle_corrections WHERE cycle_id=OLD.id)
        AND cycle_id=OLD.id AND previous_starts_on=OLD.starts_on AND previous_ends_on=OLD.ends_on
        AND starts_on=NEW.starts_on AND ends_on=NEW.ends_on);
    SELECT RAISE(ABORT,'Correction would exclude saved credits') WHERE EXISTS (
        SELECT 1 FROM cpe_claims WHERE cycle_id=OLD.id AND completed_on NOT BETWEEN NEW.starts_on AND NEW.ends_on);
    SELECT RAISE(ABORT,'Correction would exclude a renewal route') WHERE EXISTS (
        SELECT 1 FROM cycle_renewal_routes WHERE cycle_id=OLD.id AND occurred_on NOT BETWEEN NEW.starts_on AND NEW.ends_on);
    SELECT RAISE(ABORT,'Correction conflicts with a recorded renewal event') WHERE EXISTS (
        SELECT 1 FROM credential_events WHERE renewal_cycle_id=OLD.id AND occurred_on>NEW.ends_on);
    SELECT RAISE(ABORT,'Correction would exclude a cycle fee due date') WHERE EXISTS (
        SELECT 1 FROM fee_obligations WHERE cycle_id=OLD.id AND due_on BETWEEN OLD.starts_on AND OLD.ends_on
        AND due_on NOT BETWEEN NEW.starts_on AND NEW.ends_on);
END;
