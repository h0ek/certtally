CREATE UNIQUE INDEX one_award_activity_per_certification ON credential_events(certification_id)
WHERE kind='awarded' AND activity_id IS NOT NULL;

CREATE TRIGGER protect_award_activity_identity
BEFORE UPDATE ON activities
WHEN EXISTS (SELECT 1 FROM credential_events WHERE activity_id=OLD.id AND kind='awarded')
AND (OLD.id IS NOT NEW.id OR OLD.kind IS NOT NEW.kind OR OLD.related_certification_id IS NOT NEW.related_certification_id OR OLD.completed_on IS NOT NEW.completed_on OR OLD.status IS NOT NEW.status)
BEGIN
    SELECT RAISE(ABORT, 'Certification award activity identity is immutable');
END;

CREATE TRIGGER protect_award_issue_date
BEFORE UPDATE OF issued_on ON certifications
WHEN OLD.issued_on IS NOT NEW.issued_on AND EXISTS (SELECT 1 FROM credential_events WHERE certification_id=OLD.id AND kind='awarded' AND activity_id IS NOT NULL)
BEGIN
    SELECT RAISE(ABORT, 'Remove the unused award activity before correcting its issue date');
END;

CREATE TRIGGER no_self_award_credit
BEFORE INSERT ON cpe_claims
WHEN EXISTS (SELECT 1 FROM credential_events e JOIN renewal_cycles r ON r.certification_id=e.certification_id WHERE r.id=NEW.cycle_id AND e.activity_id=NEW.activity_id AND e.kind='awarded')
BEGIN
    SELECT RAISE(ABORT, 'A certification award cannot count toward its own renewal');
END;

CREATE TABLE cycle_renewal_routes (
    id TEXT PRIMARY KEY NOT NULL,
    cycle_id TEXT NOT NULL REFERENCES renewal_cycles(id) ON DELETE RESTRICT,
    kind TEXT NOT NULL CHECK (kind IN ('exam','higher_credential','course','other')),
    activity_id TEXT REFERENCES activities(id) ON DELETE RESTRICT,
    source_certification_id TEXT REFERENCES certifications(id) ON DELETE RESTRICT,
    source_title TEXT NOT NULL CHECK (length(trim(source_title)) BETWEEN 1 AND 120),
    occurred_on TEXT NOT NULL CHECK (length(occurred_on)=10 AND occurred_on >= '0001-01-01' AND date(occurred_on, '+0 days') IS occurred_on),
    status TEXT NOT NULL CHECK (status IN ('recorded','submitted','confirmed','rejected')),
    notes TEXT CHECK (notes IS NULL OR length(notes)<=20000),
    CHECK ((kind IN ('exam','course') AND activity_id IS NOT NULL AND source_certification_id IS NULL)
        OR (kind='higher_credential' AND activity_id IS NULL AND source_certification_id IS NOT NULL)
        OR (kind='other' AND activity_id IS NULL AND source_certification_id IS NULL))
) STRICT;
CREATE UNIQUE INDEX unique_activity_route ON cycle_renewal_routes(cycle_id, activity_id) WHERE activity_id IS NOT NULL;
CREATE UNIQUE INDEX unique_credential_route ON cycle_renewal_routes(cycle_id, source_certification_id) WHERE source_certification_id IS NOT NULL;
CREATE TRIGGER route_insert_scope BEFORE INSERT ON cycle_renewal_routes
BEGIN
    SELECT RAISE(ABORT, 'Route date or source conflicts with cycle') WHERE NOT EXISTS (
        SELECT 1 FROM renewal_cycles r WHERE r.id=NEW.cycle_id AND r.status<>'superseded'
        AND NEW.occurred_on BETWEEN r.starts_on AND r.ends_on
        AND r.certification_id IS NOT NEW.source_certification_id);
    SELECT RAISE(ABORT, 'Invalid activity source') WHERE NEW.activity_id IS NOT NULL AND NOT EXISTS (
        SELECT 1 FROM activities a WHERE a.id=NEW.activity_id AND a.archived=0 AND a.status='completed'
        AND a.completed_on=NEW.occurred_on AND a.title=NEW.source_title
        AND ((NEW.kind='exam' AND a.kind='exam') OR (NEW.kind='course' AND a.kind IN ('course','training','learning_path'))));
    SELECT RAISE(ABORT, 'Invalid certification source') WHERE NEW.source_certification_id IS NOT NULL AND NOT EXISTS (
        SELECT 1 FROM certifications c WHERE c.id=NEW.source_certification_id AND c.archived=0
        AND c.issued_on=NEW.occurred_on AND c.title=NEW.source_title);
END;
CREATE TRIGGER route_snapshot_immutable BEFORE UPDATE ON cycle_renewal_routes
WHEN OLD.id IS NOT NEW.id OR OLD.cycle_id IS NOT NEW.cycle_id OR OLD.kind IS NOT NEW.kind OR OLD.activity_id IS NOT NEW.activity_id OR OLD.source_certification_id IS NOT NEW.source_certification_id OR OLD.source_title IS NOT NEW.source_title OR OLD.occurred_on IS NOT NEW.occurred_on
BEGIN
    SELECT RAISE(ABORT, 'Renewal route snapshot is immutable');
END;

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
    action TEXT NOT NULL CHECK (action IN ('baseline','created','status_changed','removed')),
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
) STRICT;
INSERT INTO claim_history(cycle_id,claim_id,activity_id,activity_title,completed_on,amount_milli,unit,status,action)
SELECT cycle_id,id,activity_id,activity_title,completed_on,amount_milli,unit,status,'baseline' FROM cpe_claims;
CREATE TRIGGER claim_history_insert AFTER INSERT ON cpe_claims BEGIN
    INSERT INTO claim_history(cycle_id,claim_id,activity_id,activity_title,completed_on,amount_milli,unit,status,action)
    VALUES(NEW.cycle_id,NEW.id,NEW.activity_id,NEW.activity_title,NEW.completed_on,NEW.amount_milli,NEW.unit,NEW.status,'created');
END;
CREATE TRIGGER claim_history_status AFTER UPDATE OF status ON cpe_claims WHEN OLD.status IS NOT NEW.status BEGIN
    INSERT INTO claim_history(cycle_id,claim_id,activity_id,activity_title,completed_on,amount_milli,unit,previous_status,status,action)
    VALUES(NEW.cycle_id,NEW.id,NEW.activity_id,NEW.activity_title,NEW.completed_on,NEW.amount_milli,NEW.unit,OLD.status,NEW.status,'status_changed');
END;
CREATE TRIGGER claim_history_remove AFTER DELETE ON cpe_claims BEGIN
    INSERT INTO claim_history(cycle_id,claim_id,activity_id,activity_title,completed_on,amount_milli,unit,previous_status,action)
    VALUES(OLD.cycle_id,OLD.id,OLD.activity_id,OLD.activity_title,OLD.completed_on,OLD.amount_milli,OLD.unit,OLD.status,'removed');
END;
