CREATE TABLE cycle_category_caps (
    id TEXT PRIMARY KEY NOT NULL,
    cycle_id TEXT NOT NULL REFERENCES renewal_cycles(id) ON DELETE RESTRICT,
    label TEXT NOT NULL CHECK (length(trim(label)) BETWEEN 1 AND 120),
    maximum_milli INTEGER NOT NULL CHECK (maximum_milli BETWEEN 0 AND 9007199254740991),
    UNIQUE (cycle_id, label COLLATE NOCASE),
    UNIQUE (cycle_id, id)
) STRICT;

CREATE TABLE claim_category_assignments (
    claim_id TEXT PRIMARY KEY NOT NULL REFERENCES cpe_claims(id) ON DELETE CASCADE,
    cap_id TEXT NOT NULL REFERENCES cycle_category_caps(id) ON DELETE RESTRICT
) STRICT;

CREATE TRIGGER claim_category_scope_insert
BEFORE INSERT ON claim_category_assignments
BEGIN
    SELECT RAISE(ABORT, 'Category must belong to the claim cycle')
    WHERE NOT EXISTS (SELECT 1 FROM cpe_claims c JOIN cycle_category_caps p ON c.cycle_id = p.cycle_id WHERE c.id = NEW.claim_id AND p.id = NEW.cap_id);
END;

CREATE TRIGGER claim_category_scope_update
BEFORE UPDATE ON claim_category_assignments
BEGIN
    SELECT RAISE(ABORT, 'Category must belong to the claim cycle')
    WHERE NOT EXISTS (SELECT 1 FROM cpe_claims c JOIN cycle_category_caps p ON c.cycle_id = p.cycle_id WHERE c.id = NEW.claim_id AND p.id = NEW.cap_id);
END;

CREATE TRIGGER cap_identity_immutable
BEFORE UPDATE ON cycle_category_caps
WHEN OLD.id IS NOT NEW.id OR OLD.cycle_id IS NOT NEW.cycle_id
BEGIN
    SELECT RAISE(ABORT, 'Category identity is immutable');
END;
