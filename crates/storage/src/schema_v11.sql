DROP TRIGGER cpe_claim_snapshot_immutable;
DROP TRIGGER claim_history_insert;
DROP TRIGGER claim_history_status;
DROP TRIGGER claim_history_remove;
ALTER TABLE cpe_claims ADD COLUMN last_change_reason TEXT CHECK(last_change_reason IS NULL OR length(trim(last_change_reason)) BETWEEN 1 AND 2000);
ALTER TABLE claim_history RENAME TO claim_history_v10;
CREATE TABLE claim_history (
    sequence INTEGER PRIMARY KEY,
    cycle_id TEXT NOT NULL REFERENCES renewal_cycles(id) ON DELETE RESTRICT,
    claim_id TEXT NOT NULL,
    activity_id TEXT NOT NULL,
    activity_title TEXT NOT NULL,
    completed_on TEXT NOT NULL,
    amount_milli INTEGER NOT NULL,
    unit TEXT NOT NULL,
    previous_status TEXT,
    status TEXT,
    action TEXT NOT NULL CHECK(action IN ('baseline','created','status_changed','removed','corrected')),
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    previous_amount_milli INTEGER,
    reason TEXT CHECK(reason IS NULL OR length(trim(reason)) BETWEEN 1 AND 2000)
) STRICT;
INSERT INTO claim_history(sequence,cycle_id,claim_id,activity_id,activity_title,completed_on,amount_milli,unit,previous_status,status,action,recorded_at)
SELECT sequence,cycle_id,claim_id,activity_id,activity_title,completed_on,amount_milli,unit,previous_status,status,action,recorded_at FROM claim_history_v10;
DROP TABLE claim_history_v10;
CREATE TRIGGER cpe_claim_snapshot_immutable BEFORE UPDATE ON cpe_claims
WHEN OLD.id IS NOT NEW.id OR OLD.cycle_id IS NOT NEW.cycle_id OR OLD.activity_id IS NOT NEW.activity_id OR OLD.activity_title IS NOT NEW.activity_title OR OLD.completed_on IS NOT NEW.completed_on OR OLD.unit IS NOT NEW.unit
BEGIN SELECT RAISE(ABORT,'Claim identity is immutable'); END;
CREATE TRIGGER cpe_claim_change_reason BEFORE UPDATE ON cpe_claims
WHEN OLD.amount_milli IS NOT NEW.amount_milli OR OLD.status IS NOT NEW.status
BEGIN
    SELECT RAISE(ABORT,'Claim correction requires a reason') WHERE NEW.last_change_reason IS NULL;
    SELECT RAISE(ABORT,'Claim belongs to a read-only cycle') WHERE NOT EXISTS (
        SELECT 1 FROM renewal_cycles r JOIN certifications c ON c.id=r.certification_id
        WHERE r.id=OLD.cycle_id AND r.status<>'superseded' AND c.archived=0);
END;
CREATE TRIGGER cpe_claim_no_delete BEFORE DELETE ON cpe_claims
BEGIN SELECT RAISE(ABORT,'Exclude claims instead of deleting them'); END;
CREATE TRIGGER claim_history_insert AFTER INSERT ON cpe_claims BEGIN
    INSERT INTO claim_history(cycle_id,claim_id,activity_id,activity_title,completed_on,amount_milli,unit,status,action)
    VALUES(NEW.cycle_id,NEW.id,NEW.activity_id,NEW.activity_title,NEW.completed_on,NEW.amount_milli,NEW.unit,NEW.status,'created');
END;
CREATE TRIGGER claim_history_change AFTER UPDATE ON cpe_claims
WHEN OLD.amount_milli IS NOT NEW.amount_milli OR OLD.status IS NOT NEW.status
BEGIN
    INSERT INTO claim_history(cycle_id,claim_id,activity_id,activity_title,completed_on,amount_milli,unit,previous_status,status,action,previous_amount_milli,reason)
    VALUES(NEW.cycle_id,NEW.id,NEW.activity_id,NEW.activity_title,NEW.completed_on,NEW.amount_milli,NEW.unit,OLD.status,NEW.status,CASE WHEN OLD.amount_milli IS NOT NEW.amount_milli THEN 'corrected' ELSE 'status_changed' END,OLD.amount_milli,NEW.last_change_reason);
END;
CREATE TRIGGER claim_history_immutable_update BEFORE UPDATE ON claim_history
BEGIN SELECT RAISE(ABORT,'Claim history is immutable'); END;
CREATE TRIGGER claim_history_immutable_delete BEFORE DELETE ON claim_history
BEGIN SELECT RAISE(ABORT,'Claim history is immutable'); END;
