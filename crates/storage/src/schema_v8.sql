CREATE TABLE fee_obligations (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL CHECK(length(trim(title)) BETWEEN 1 AND 120),
    due_on TEXT CHECK(due_on IS NULL OR (length(due_on)=10 AND due_on >= '0001-01-01' AND date(due_on,'+0 days') IS due_on)),
    amount_minor INTEGER CHECK(amount_minor BETWEEN 0 AND 1000000000000),
    currency TEXT NOT NULL CHECK(currency GLOB '[A-Z][A-Z][A-Z]'),
    exponent INTEGER NOT NULL CHECK(exponent BETWEEN 0 AND 4),
    cycle_id TEXT REFERENCES renewal_cycles(id) ON DELETE RESTRICT,
    notes TEXT CHECK(notes IS NULL OR length(notes)<=20000),
    waived INTEGER NOT NULL DEFAULT 0 CHECK(waived IN (0,1))
) STRICT;
CREATE TABLE fee_certifications (
    fee_id TEXT NOT NULL REFERENCES fee_obligations(id) ON DELETE CASCADE,
    certification_id TEXT NOT NULL REFERENCES certifications(id) ON DELETE RESTRICT,
    PRIMARY KEY(fee_id,certification_id)
) STRICT;
CREATE TABLE fee_payments (
    id TEXT PRIMARY KEY NOT NULL,
    fee_id TEXT NOT NULL REFERENCES fee_obligations(id) ON DELETE RESTRICT,
    paid_on TEXT NOT NULL CHECK(length(paid_on)=10 AND paid_on >= '0001-01-01' AND date(paid_on,'+0 days') IS paid_on),
    amount_minor INTEGER NOT NULL CHECK(amount_minor BETWEEN 1 AND 1000000000000),
    reference TEXT CHECK(reference IS NULL OR length(reference)<=500),
    notes TEXT CHECK(notes IS NULL OR length(notes)<=20000)
) STRICT;
CREATE INDEX fee_payment_parent ON fee_payments(fee_id);
CREATE INDEX fee_certification_parent ON fee_certifications(certification_id);
CREATE TRIGGER fee_money_identity BEFORE UPDATE OF currency,exponent ON fee_obligations
WHEN (OLD.currency IS NOT NEW.currency OR OLD.exponent IS NOT NEW.exponent) AND EXISTS(SELECT 1 FROM fee_payments WHERE fee_id=OLD.id)
BEGIN SELECT RAISE(ABORT,'Currency and precision cannot change after payments'); END;
CREATE TRIGGER fee_waiver_guard BEFORE UPDATE OF waived ON fee_obligations
WHEN NEW.waived=1 AND EXISTS(SELECT 1 FROM fee_payments WHERE fee_id=OLD.id)
BEGIN SELECT RAISE(ABORT,'A paid fee cannot be waived'); END;
CREATE TRIGGER no_waived_payment BEFORE INSERT ON fee_payments
WHEN EXISTS(SELECT 1 FROM fee_obligations WHERE id=NEW.fee_id AND waived=1)
BEGIN SELECT RAISE(ABORT,'Cannot pay a waived fee'); END;
CREATE TABLE evidence_files (
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
    certification_id TEXT REFERENCES certifications(id) ON DELETE RESTRICT,
    activity_id TEXT REFERENCES activities(id) ON DELETE RESTRICT,
    fee_id TEXT REFERENCES fee_obligations(id) ON DELETE RESTRICT,
    label TEXT NOT NULL CHECK(length(trim(label)) BETWEEN 1 AND 255),
    original_name TEXT NOT NULL CHECK(length(original_name) BETWEEN 1 AND 255),
    extension TEXT NOT NULL CHECK(extension IN ('pdf','png','jpg','jpeg','txt','bin')),
    evidence_type TEXT NOT NULL CHECK(evidence_type IN ('certificate','completion','payment','email','screenshot','other')),
    sha256 TEXT NOT NULL CHECK(length(sha256)=64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    size_bytes INTEGER NOT NULL CHECK(size_bytes BETWEEN 1 AND 67108864),
    notes TEXT CHECK(notes IS NULL OR length(notes)<=20000),
    CHECK((certification_id IS NOT NULL)+(activity_id IS NOT NULL)+(fee_id IS NOT NULL)=1)
) STRICT;
CREATE TRIGGER evidence_identity BEFORE UPDATE ON evidence_files
WHEN OLD.id IS NOT NEW.id OR OLD.certification_id IS NOT NEW.certification_id OR OLD.activity_id IS NOT NEW.activity_id OR OLD.fee_id IS NOT NEW.fee_id OR OLD.original_name IS NOT NEW.original_name OR OLD.extension IS NOT NEW.extension OR OLD.sha256 IS NOT NEW.sha256 OR OLD.size_bytes IS NOT NEW.size_bytes
BEGIN SELECT RAISE(ABORT,'Evidence identity is immutable'); END;
