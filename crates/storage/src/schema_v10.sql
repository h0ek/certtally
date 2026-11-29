DROP TRIGGER evidence_identity;
ALTER TABLE evidence_files RENAME TO evidence_files_v9;
CREATE TABLE evidence_files (
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id)=36),
    certification_id TEXT REFERENCES certifications(id) ON DELETE RESTRICT,
    activity_id TEXT REFERENCES activities(id) ON DELETE RESTRICT,
    fee_id TEXT REFERENCES fee_obligations(id) ON DELETE RESTRICT,
    label TEXT NOT NULL CHECK(length(trim(label)) BETWEEN 1 AND 255),
    original_name TEXT NOT NULL CHECK(length(original_name) BETWEEN 1 AND 255),
    extension TEXT NOT NULL CHECK(extension IN ('pdf','png','jpg','jpeg','webp','txt','bin')),
    evidence_type TEXT NOT NULL CHECK(evidence_type IN ('certificate','completion','payment','email','screenshot','attendance','badge','other')),
    sha256 TEXT NOT NULL CHECK(length(sha256)=64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    size_bytes INTEGER NOT NULL CHECK(size_bytes BETWEEN 1 AND 67108864),
    notes TEXT CHECK(notes IS NULL OR length(notes)<=20000),
    verification_url TEXT CHECK(verification_url IS NULL OR (length(verification_url) BETWEEN 9 AND 2048 AND substr(verification_url,1,8)='https://')),
    CHECK((certification_id IS NOT NULL)+(activity_id IS NOT NULL)+(fee_id IS NOT NULL)=1)
) STRICT;
INSERT INTO evidence_files(id,certification_id,activity_id,fee_id,label,original_name,extension,evidence_type,sha256,size_bytes,notes) SELECT id,certification_id,activity_id,fee_id,label,original_name,extension,evidence_type,sha256,size_bytes,notes FROM evidence_files_v9;
DROP TABLE evidence_files_v9;
CREATE TRIGGER evidence_identity BEFORE UPDATE ON evidence_files
WHEN OLD.id IS NOT NEW.id OR OLD.certification_id IS NOT NEW.certification_id OR OLD.activity_id IS NOT NEW.activity_id OR OLD.fee_id IS NOT NEW.fee_id OR OLD.original_name IS NOT NEW.original_name OR OLD.extension IS NOT NEW.extension OR OLD.sha256 IS NOT NEW.sha256 OR OLD.size_bytes IS NOT NEW.size_bytes
BEGIN SELECT RAISE(ABORT,'Evidence identity is immutable'); END;
