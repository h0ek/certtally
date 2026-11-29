CREATE TABLE renewal_programs (
    id TEXT PRIMARY KEY CHECK (length(trim(id)) > 0),
    name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 120),
    provider TEXT CHECK (provider IS NULL OR length(trim(provider)) BETWEEN 1 AND 120),
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1))
) STRICT;

CREATE TABLE program_versions (
    id TEXT PRIMARY KEY CHECK (length(trim(id)) > 0),
    program_id TEXT NOT NULL REFERENCES renewal_programs(id) ON DELETE RESTRICT,
    revision INTEGER NOT NULL CHECK (revision > 0),
    source_url TEXT,
    verified_on TEXT CHECK (verified_on IS NULL OR (length(verified_on) = 10 AND verified_on >= '0001-01-01' AND date(verified_on, '+0 days') IS verified_on)),
    effective_on TEXT CHECK (effective_on IS NULL OR (length(effective_on) = 10 AND effective_on >= '0001-01-01' AND date(effective_on, '+0 days') IS effective_on)),
    cycle_months INTEGER CHECK (cycle_months > 0 AND cycle_months <= 4294967295),
    credit_unit TEXT CHECK (credit_unit IS NULL OR length(trim(credit_unit)) BETWEEN 1 AND 120),
    cycle_minimum_milli INTEGER CHECK (cycle_minimum_milli >= 0),
    annual_minimum_milli INTEGER CHECK (annual_minimum_milli >= 0),
    annual_period TEXT NOT NULL DEFAULT 'unknown' CHECK (annual_period IN ('unknown', 'calendar_year', 'anniversary', 'custom')),
    fee_cadence TEXT NOT NULL DEFAULT 'unknown' CHECK (fee_cadence IN ('unknown', 'none', 'annual', 'per_cycle', 'custom')),
    fee_minor INTEGER CHECK (fee_minor >= 0),
    fee_currency TEXT CHECK (fee_currency GLOB '[A-Z][A-Z][A-Z]'),
    fee_exponent INTEGER CHECK (fee_exponent BETWEEN 0 AND 4),
    notes TEXT,
    UNIQUE (program_id, revision),
    CHECK (credit_unit IS NOT NULL OR (cycle_minimum_milli IS NULL AND annual_minimum_milli IS NULL)),
    CHECK ((fee_minor IS NULL AND fee_currency IS NULL AND fee_exponent IS NULL)
        OR (fee_minor IS NOT NULL AND fee_currency IS NOT NULL AND fee_exponent IS NOT NULL)),
    CHECK (fee_cadence <> 'none' OR fee_minor IS NULL)
) STRICT;

CREATE TRIGGER immutable_program_version
BEFORE UPDATE ON program_versions
BEGIN
    SELECT RAISE(ABORT, 'Create a new program revision instead');
END;

CREATE TABLE certifications (
    id TEXT PRIMARY KEY CHECK (length(trim(id)) > 0),
    title TEXT NOT NULL CHECK (length(trim(title)) BETWEEN 1 AND 120),
    provider TEXT CHECK (provider IS NULL OR length(trim(provider)) BETWEEN 1 AND 120),
    kind TEXT NOT NULL CHECK (kind IN ('renewable', 'fixed_expiry', 'lifetime', 'unknown')),
    issued_on TEXT CHECK (issued_on IS NULL OR (length(issued_on) = 10 AND issued_on >= '0001-01-01' AND date(issued_on, '+0 days') IS issued_on)),
    expires_on TEXT CHECK (expires_on IS NULL OR (length(expires_on) = 10 AND expires_on >= '0001-01-01' AND date(expires_on, '+0 days') IS expires_on)),
    credential_id TEXT,
    certificate_number TEXT,
    category_id INTEGER REFERENCES categories(id) ON DELETE RESTRICT,
    url TEXT,
    notes TEXT,
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    CHECK (kind <> 'lifetime' OR expires_on IS NULL),
    CHECK (issued_on IS NULL OR expires_on IS NULL OR issued_on <= expires_on)
) STRICT;

CREATE TABLE renewal_cycles (
    id TEXT PRIMARY KEY CHECK (length(trim(id)) > 0),
    certification_id TEXT NOT NULL REFERENCES certifications(id) ON DELETE RESTRICT,
    program_version_id TEXT REFERENCES program_versions(id) ON DELETE RESTRICT,
    starts_on TEXT NOT NULL CHECK ((length(starts_on) = 10 AND starts_on >= '0001-01-01' AND date(starts_on, '+0 days') IS starts_on)),
    ends_on TEXT NOT NULL CHECK ((length(ends_on) = 10 AND ends_on >= '0001-01-01' AND date(ends_on, '+0 days') IS ends_on)),
    status TEXT NOT NULL DEFAULT 'recorded' CHECK (status IN ('recorded', 'renewed', 'closed', 'superseded')),
    notes TEXT,
    CHECK (starts_on <= ends_on),
    UNIQUE (certification_id, starts_on, ends_on)
) STRICT;

CREATE INDEX renewal_cycles_certification_dates ON renewal_cycles(certification_id, starts_on, ends_on);

CREATE TRIGGER validate_cycle_insert
BEFORE INSERT ON renewal_cycles
BEGIN
    SELECT RAISE(ABORT, 'Renewal cycle requires renewable certification')
    WHERE NOT EXISTS (SELECT 1 FROM certifications WHERE id = NEW.certification_id AND kind = 'renewable');
    SELECT RAISE(ABORT, 'Overlapping renewal cycles')
    WHERE EXISTS (SELECT 1 FROM renewal_cycles WHERE certification_id = NEW.certification_id
        AND starts_on <= NEW.ends_on AND ends_on >= NEW.starts_on);
END;

CREATE TRIGGER validate_cycle_update
BEFORE UPDATE ON renewal_cycles
BEGIN
    SELECT RAISE(ABORT, 'Renewal cycle identity and rule revision are immutable')
    WHERE OLD.id IS NOT NEW.id OR OLD.certification_id IS NOT NEW.certification_id
        OR OLD.program_version_id IS NOT NEW.program_version_id;
    SELECT RAISE(ABORT, 'Overlapping renewal cycles')
    WHERE EXISTS (SELECT 1 FROM renewal_cycles WHERE certification_id = NEW.certification_id
        AND id <> OLD.id AND starts_on <= NEW.ends_on AND ends_on >= NEW.starts_on);
END;

CREATE TRIGGER validate_certification_kind_update
BEFORE UPDATE OF kind ON certifications
WHEN NEW.kind <> 'renewable'
BEGIN
    SELECT RAISE(ABORT, 'Certification has renewal history')
    WHERE EXISTS (SELECT 1 FROM renewal_cycles WHERE certification_id = OLD.id);
END;

CREATE TABLE activities (
    id TEXT PRIMARY KEY CHECK (length(trim(id)) > 0),
    title TEXT NOT NULL CHECK (length(trim(title)) BETWEEN 1 AND 120),
    provider TEXT CHECK (provider IS NULL OR length(trim(provider)) BETWEEN 1 AND 120),
    kind TEXT NOT NULL CHECK (kind IN ('course', 'training', 'conference', 'learning_path', 'lab', 'exam', 'workshop', 'webinar', 'publication', 'teaching', 'self_study', 'work_experience', 'custom')),
    status TEXT NOT NULL DEFAULT 'unknown' CHECK (status IN ('planned', 'completed', 'unknown')),
    started_on TEXT CHECK (started_on IS NULL OR (length(started_on) = 10 AND started_on >= '0001-01-01' AND date(started_on, '+0 days') IS started_on)),
    completed_on TEXT CHECK (completed_on IS NULL OR (length(completed_on) = 10 AND completed_on >= '0001-01-01' AND date(completed_on, '+0 days') IS completed_on)),
    hours_milli INTEGER CHECK (hours_milli >= 0),
    official_credit_milli INTEGER CHECK (official_credit_milli >= 0),
    official_credit_unit TEXT CHECK (official_credit_unit IS NULL OR length(trim(official_credit_unit)) BETWEEN 1 AND 120),
    claimed_credit_milli INTEGER CHECK (claimed_credit_milli >= 0),
    claimed_credit_unit TEXT CHECK (claimed_credit_unit IS NULL OR length(trim(claimed_credit_unit)) BETWEEN 1 AND 120),
    category_id INTEGER REFERENCES categories(id) ON DELETE RESTRICT,
    related_certification_id TEXT REFERENCES certifications(id) ON DELETE RESTRICT,
    instructor TEXT,
    location TEXT,
    delivery_mode TEXT,
    reference TEXT,
    url TEXT,
    notes TEXT,
    evidence_required INTEGER CHECK (evidence_required IN (0, 1)),
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    CHECK (started_on IS NULL OR completed_on IS NULL OR started_on <= completed_on)
) STRICT;

CREATE INDEX activities_completion ON activities(completed_on);

CREATE TABLE credential_events (
    id TEXT PRIMARY KEY CHECK (length(trim(id)) > 0),
    certification_id TEXT REFERENCES certifications(id) ON DELETE RESTRICT,
    activity_id TEXT REFERENCES activities(id) ON DELETE RESTRICT,
    renewal_cycle_id TEXT REFERENCES renewal_cycles(id) ON DELETE RESTRICT,
    kind TEXT NOT NULL CHECK (kind IN ('awarded', 'exam_passed', 'renewed', 'reinstated')),
    occurred_on TEXT NOT NULL CHECK ((length(occurred_on) = 10 AND occurred_on >= '0001-01-01' AND date(occurred_on, '+0 days') IS occurred_on)),
    reference TEXT,
    notes TEXT,
    CHECK (certification_id IS NOT NULL OR activity_id IS NOT NULL),
    CHECK (renewal_cycle_id IS NULL OR certification_id IS NOT NULL)
) STRICT;

CREATE TRIGGER validate_event_cycle_insert
BEFORE INSERT ON credential_events
WHEN NEW.renewal_cycle_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT, 'Renewal event belongs to another certification')
    WHERE NOT EXISTS (SELECT 1 FROM renewal_cycles WHERE id = NEW.renewal_cycle_id AND certification_id = NEW.certification_id);
END;

CREATE TRIGGER validate_event_cycle_update
BEFORE UPDATE ON credential_events
WHEN NEW.renewal_cycle_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT, 'Renewal event belongs to another certification')
    WHERE NOT EXISTS (SELECT 1 FROM renewal_cycles WHERE id = NEW.renewal_cycle_id AND certification_id = NEW.certification_id);
END;
