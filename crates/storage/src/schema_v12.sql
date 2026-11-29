CREATE VIEW activity_credit_basis AS
SELECT id, json_array(status, archived, completed_on, hours_milli, official_credit_milli,
    official_credit_unit, claimed_credit_milli, claimed_credit_unit) AS basis FROM activities;
CREATE TABLE claim_source_reviews (
    sequence INTEGER PRIMARY KEY,
    claim_id TEXT NOT NULL REFERENCES cpe_claims(id) ON DELETE RESTRICT,
    basis TEXT NOT NULL,
    reviewed_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
) STRICT;
CREATE INDEX claim_source_reviews_entry ON claim_source_reviews(claim_id, sequence);
INSERT INTO claim_source_reviews(claim_id,basis)
SELECT q.id,a.basis FROM cpe_claims q JOIN activity_credit_basis a ON a.id=q.activity_id;
CREATE TRIGGER remember_claim_basis AFTER INSERT ON cpe_claims BEGIN
    INSERT INTO claim_source_reviews(claim_id,basis) SELECT NEW.id,basis FROM activity_credit_basis WHERE id=NEW.activity_id;
END;
CREATE TRIGGER preserve_claim_review BEFORE UPDATE ON claim_source_reviews BEGIN
    SELECT RAISE(ABORT,'Claim source reviews are immutable');
END;
CREATE TRIGGER preserve_claim_review_delete BEFORE DELETE ON claim_source_reviews BEGIN
    SELECT RAISE(ABORT,'Claim source reviews are immutable');
END;
CREATE TABLE legacy_import_source (
    digest TEXT PRIMARY KEY NOT NULL CHECK(length(digest)=64 AND digest NOT GLOB '*[^0-9a-f]*'),
    with_evidence INTEGER NOT NULL CHECK(with_evidence IN (0,1))
) STRICT;
CREATE TABLE legacy_mapping (
    old_id INTEGER PRIMARY KEY,
    new_id TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL CHECK(kind IN ('certification','activity'))
) STRICT;
CREATE TABLE cycle_credit_grace (
    cycle_id TEXT PRIMARY KEY NOT NULL REFERENCES renewal_cycles(id) ON DELETE RESTRICT,
    days INTEGER NOT NULL CHECK(days=90)
) STRICT;
CREATE VIEW cycle_credit_windows AS
SELECT r.id, r.starts_on, coalesce(date(r.ends_on,'+' || coalesce(g.days,0) || ' days'),'9999-12-31') AS credit_ends_on
FROM renewal_cycles r LEFT JOIN cycle_credit_grace g ON g.cycle_id=r.id;
DROP TRIGGER cpe_claim_insert_scope;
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
            AND a.completed_on BETWEEN r.starts_on AND (SELECT credit_ends_on FROM cycle_credit_windows WHERE id=r.id)
            AND p.credit_unit = NEW.unit
    );
END;
DROP TRIGGER guard_cycle_date_correction;
CREATE TRIGGER guard_cycle_date_correction BEFORE UPDATE OF starts_on,ends_on ON renewal_cycles
WHEN OLD.starts_on IS NOT NEW.starts_on OR OLD.ends_on IS NOT NEW.ends_on
BEGIN
    SELECT RAISE(ABORT,'Cycle correction requires an audit entry') WHERE NOT EXISTS (
        SELECT 1 FROM cycle_corrections WHERE sequence=(SELECT max(sequence) FROM cycle_corrections WHERE cycle_id=OLD.id)
        AND cycle_id=OLD.id AND previous_starts_on=OLD.starts_on AND previous_ends_on=OLD.ends_on
        AND starts_on=NEW.starts_on AND ends_on=NEW.ends_on);
    SELECT RAISE(ABORT,'Correction would exclude saved credits') WHERE EXISTS (
        SELECT 1 FROM cpe_claims WHERE cycle_id=OLD.id AND completed_on NOT BETWEEN NEW.starts_on AND coalesce(date(NEW.ends_on, '+' || coalesce((SELECT days FROM cycle_credit_grace WHERE cycle_id=OLD.id),0) || ' days'), '9999-12-31'));
    SELECT RAISE(ABORT,'Correction would exclude a renewal route') WHERE EXISTS (
        SELECT 1 FROM cycle_renewal_routes WHERE cycle_id=OLD.id AND occurred_on NOT BETWEEN NEW.starts_on AND NEW.ends_on);
    SELECT RAISE(ABORT,'Correction conflicts with a recorded renewal event') WHERE EXISTS (
        SELECT 1 FROM credential_events WHERE renewal_cycle_id=OLD.id AND occurred_on>NEW.ends_on);
    SELECT RAISE(ABORT,'Correction would exclude a cycle fee due date') WHERE EXISTS (
        SELECT 1 FROM fee_obligations WHERE cycle_id=OLD.id AND due_on BETWEEN OLD.starts_on AND OLD.ends_on
        AND due_on NOT BETWEEN NEW.starts_on AND NEW.ends_on);
END;
CREATE TABLE independent_credit_periods (
    cycle_id TEXT PRIMARY KEY NOT NULL REFERENCES renewal_cycles(id) ON DELETE RESTRICT
) STRICT;
DROP TRIGGER protect_certification_cycle_dates;
CREATE TRIGGER protect_certification_cycle_dates
BEFORE UPDATE OF issued_on, expires_on ON certifications
BEGIN
    SELECT RAISE(ABORT, 'Issue date cannot follow renewal history')
    WHERE NEW.issued_on IS NOT NULL AND EXISTS (
        SELECT 1 FROM renewal_cycles WHERE certification_id = OLD.id AND starts_on < NEW.issued_on
    );
    SELECT RAISE(ABORT, 'Expiry must include recorded renewal history')
    WHERE NEW.expires_on IS NOT NULL AND EXISTS (
        SELECT 1 FROM renewal_cycles WHERE certification_id = OLD.id AND id NOT IN (SELECT cycle_id FROM independent_credit_periods) AND ends_on > NEW.expires_on
    );
    SELECT RAISE(ABORT, 'Use renewal history to change current expiry')
    WHERE EXISTS (
        SELECT 1 FROM renewal_cycles WHERE certification_id = OLD.id AND id NOT IN (SELECT cycle_id FROM independent_credit_periods) AND status = 'recorded'
            AND ends_on IS NOT NEW.expires_on
    );
END;
CREATE TABLE fee_amf (
    fee_id TEXT PRIMARY KEY NOT NULL REFERENCES fee_obligations(id) ON DELETE CASCADE
) STRICT;

PRAGMA legacy_alter_table=ON;
CREATE TABLE renewal_cycles_rebuilt (
    id TEXT PRIMARY KEY CHECK (length(trim(id)) > 0),
    certification_id TEXT NOT NULL REFERENCES certifications(id) ON DELETE RESTRICT,
    program_version_id TEXT REFERENCES program_versions(id) ON DELETE RESTRICT,
    starts_on TEXT NOT NULL CHECK (length(starts_on)=10 AND starts_on >= '0001-01-01' AND date(starts_on,'+0 days') IS starts_on),
    ends_on TEXT NOT NULL CHECK (length(ends_on)=10 AND ends_on >= '0001-01-01' AND date(ends_on,'+0 days') IS ends_on),
    status TEXT NOT NULL DEFAULT 'recorded' CHECK (status IN ('recorded','renewed','closed','superseded')),
    notes TEXT,
    CHECK (starts_on<=ends_on)
) STRICT;
INSERT INTO renewal_cycles_rebuilt(rowid,id,certification_id,program_version_id,starts_on,ends_on,status,notes)
SELECT rowid,id,certification_id,program_version_id,starts_on,ends_on,status,notes FROM renewal_cycles;
DROP TABLE renewal_cycles;
ALTER TABLE renewal_cycles_rebuilt RENAME TO renewal_cycles;
PRAGMA legacy_alter_table=OFF;
CREATE INDEX renewal_cycles_certification_dates ON renewal_cycles(certification_id,starts_on,ends_on);
CREATE UNIQUE INDEX renewal_cycles_unique_live_dates ON renewal_cycles(certification_id,starts_on,ends_on)
WHERE status<>'superseded';

CREATE TABLE cycle_renewal_origins (
    cycle_id TEXT PRIMARY KEY NOT NULL REFERENCES renewal_cycles(id) ON DELETE RESTRICT,
    previous_cycle_id TEXT NOT NULL REFERENCES renewal_cycles(id) ON DELETE RESTRICT,
    previous_expiry TEXT,
    shortening_sequence INTEGER REFERENCES cycle_corrections(sequence) ON DELETE RESTRICT,
    CHECK(cycle_id<>previous_cycle_id)
) STRICT;
CREATE TRIGGER cycle_renewal_origin_no_update BEFORE UPDATE ON cycle_renewal_origins
BEGIN SELECT RAISE(ABORT,'Renewal origin is immutable'); END;
CREATE TRIGGER cycle_renewal_origin_no_delete BEFORE DELETE ON cycle_renewal_origins
BEGIN SELECT RAISE(ABORT,'Renewal origin is immutable'); END;

CREATE TABLE cycle_voids (
    cycle_id TEXT PRIMARY KEY NOT NULL REFERENCES renewal_cycles(id) ON DELETE RESTRICT,
    previous_status TEXT NOT NULL CHECK(previous_status IN ('recorded','closed')),
    restored_cycle_id TEXT REFERENCES renewal_cycles(id) ON DELETE RESTRICT,
    expiry_before TEXT,
    expiry_after TEXT,
    reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 1 AND 2000),
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
) STRICT;
CREATE TRIGGER cycle_void_no_update BEFORE UPDATE ON cycle_voids
BEGIN SELECT RAISE(ABORT,'Cycle void history is immutable'); END;
CREATE TRIGGER cycle_void_no_delete BEFORE DELETE ON cycle_voids
BEGIN SELECT RAISE(ABORT,'Cycle void history is immutable'); END;

CREATE TRIGGER validate_cycle_insert BEFORE INSERT ON renewal_cycles
BEGIN
    SELECT RAISE(ABORT,'Renewal cycle requires renewable certification')
    WHERE NOT EXISTS(SELECT 1 FROM certifications WHERE id=NEW.certification_id AND kind='renewable');
    SELECT RAISE(ABORT,'Overlapping renewal cycles') WHERE NEW.status<>'superseded' AND EXISTS(
        SELECT 1 FROM renewal_cycles WHERE certification_id=NEW.certification_id AND status<>'superseded'
            AND starts_on<=NEW.ends_on AND ends_on>=NEW.starts_on);
END;
CREATE TRIGGER validate_cycle_update BEFORE UPDATE ON renewal_cycles
BEGIN
    SELECT RAISE(ABORT,'Voided cycles are read-only') WHERE OLD.status='superseded';
    SELECT RAISE(ABORT,'Cycle void requires an audit entry') WHERE NEW.status='superseded'
        AND NOT EXISTS(SELECT 1 FROM cycle_voids WHERE cycle_id=OLD.id AND previous_status=OLD.status);
    SELECT RAISE(ABORT,'Renewal cycle identity and rule revision are immutable')
    WHERE OLD.id IS NOT NEW.id OR OLD.certification_id IS NOT NEW.certification_id
        OR OLD.program_version_id IS NOT NEW.program_version_id;
    SELECT RAISE(ABORT,'Overlapping renewal cycles') WHERE NEW.status<>'superseded' AND EXISTS(
        SELECT 1 FROM renewal_cycles WHERE certification_id=NEW.certification_id AND id<>OLD.id
            AND status<>'superseded' AND starts_on<=NEW.ends_on AND ends_on>=NEW.starts_on);
END;
CREATE TRIGGER guard_cycle_date_correction BEFORE UPDATE OF starts_on,ends_on ON renewal_cycles
WHEN OLD.starts_on IS NOT NEW.starts_on OR OLD.ends_on IS NOT NEW.ends_on
BEGIN
    SELECT RAISE(ABORT,'Cycle correction requires an audit entry') WHERE NOT EXISTS (
        SELECT 1 FROM cycle_corrections WHERE sequence=(SELECT max(sequence) FROM cycle_corrections WHERE cycle_id=OLD.id)
        AND cycle_id=OLD.id AND previous_starts_on=OLD.starts_on AND previous_ends_on=OLD.ends_on
        AND starts_on=NEW.starts_on AND ends_on=NEW.ends_on);
    SELECT RAISE(ABORT,'Correction would exclude saved credits') WHERE EXISTS (
        SELECT 1 FROM cpe_claims WHERE cycle_id=OLD.id AND completed_on NOT BETWEEN NEW.starts_on AND coalesce(date(NEW.ends_on, '+' || coalesce((SELECT days FROM cycle_credit_grace WHERE cycle_id=OLD.id),0) || ' days'), '9999-12-31'));
    SELECT RAISE(ABORT,'Correction would exclude a renewal route') WHERE EXISTS (
        SELECT 1 FROM cycle_renewal_routes WHERE cycle_id=OLD.id AND occurred_on NOT BETWEEN NEW.starts_on AND NEW.ends_on);
    SELECT RAISE(ABORT,'Correction conflicts with a recorded renewal event') WHERE EXISTS (
        SELECT 1 FROM credential_events WHERE renewal_cycle_id=OLD.id AND occurred_on>NEW.ends_on);
    SELECT RAISE(ABORT,'Correction would exclude a cycle fee due date') WHERE EXISTS (
        SELECT 1 FROM fee_obligations WHERE cycle_id=OLD.id AND due_on BETWEEN OLD.starts_on AND OLD.ends_on
        AND due_on NOT BETWEEN NEW.starts_on AND NEW.ends_on);
END;
DROP TRIGGER protect_certification_cycle_dates;
CREATE TRIGGER protect_certification_cycle_dates BEFORE UPDATE OF issued_on,expires_on ON certifications
BEGIN
    SELECT RAISE(ABORT,'Issue date cannot follow renewal history') WHERE NEW.issued_on IS NOT NULL AND EXISTS (
        SELECT 1 FROM renewal_cycles WHERE certification_id=OLD.id AND status<>'superseded' AND starts_on<NEW.issued_on);
    SELECT RAISE(ABORT,'Expiry must include recorded renewal history') WHERE NEW.expires_on IS NOT NULL AND EXISTS (
        SELECT 1 FROM renewal_cycles WHERE certification_id=OLD.id AND status<>'superseded'
            AND id NOT IN (SELECT cycle_id FROM independent_credit_periods) AND ends_on>NEW.expires_on);
    SELECT RAISE(ABORT,'Use renewal history to change current expiry') WHERE EXISTS (
        SELECT 1 FROM renewal_cycles WHERE certification_id=OLD.id AND status='recorded'
            AND id NOT IN (SELECT cycle_id FROM independent_credit_periods) AND ends_on IS NOT NEW.expires_on);
END;

CREATE TRIGGER void_cycle_no_route_update BEFORE UPDATE ON cycle_renewal_routes
WHEN EXISTS(SELECT 1 FROM renewal_cycles WHERE id=OLD.cycle_id AND status='superseded')
BEGIN SELECT RAISE(ABORT,'Voided cycles are read-only'); END;
CREATE TRIGGER void_cycle_no_route_delete BEFORE DELETE ON cycle_renewal_routes
WHEN EXISTS(SELECT 1 FROM renewal_cycles WHERE id=OLD.cycle_id AND status='superseded')
BEGIN SELECT RAISE(ABORT,'Voided cycles are read-only'); END;
CREATE TRIGGER void_cycle_no_fee_insert BEFORE INSERT ON fee_obligations
WHEN EXISTS(SELECT 1 FROM renewal_cycles WHERE id=NEW.cycle_id AND status='superseded')
BEGIN SELECT RAISE(ABORT,'Choose a cycle that has not been voided'); END;
CREATE TRIGGER void_cycle_no_fee_relink BEFORE UPDATE OF cycle_id ON fee_obligations
WHEN OLD.cycle_id IS NOT NEW.cycle_id AND EXISTS(SELECT 1 FROM renewal_cycles WHERE id=NEW.cycle_id AND status='superseded')
BEGIN SELECT RAISE(ABORT,'Choose a cycle that has not been voided'); END;
