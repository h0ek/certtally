CREATE TEMP VIEW certifications AS
SELECT c.* FROM main.certifications c, report_filter f
WHERE (f.cert='' OR instr(text_fold(c.title),f.cert)>0)
AND (f.provider='' OR instr(text_fold(c.provider),f.provider)>0);

CREATE TEMP VIEW report_activity_links AS
SELECT a.id AS activity_id,a.related_certification_id AS certification_id,NULL AS claim_status
FROM main.activities a WHERE a.related_certification_id IS NOT NULL
UNION ALL
SELECT e.activity_id,e.certification_id,NULL FROM main.credential_events e WHERE e.activity_id IS NOT NULL
UNION ALL
SELECT q.activity_id,r.certification_id,q.status FROM main.cpe_claims q
JOIN main.renewal_cycles r ON r.id=q.cycle_id WHERE r.status<>'superseded';

CREATE TEMP VIEW activities AS
SELECT a.* FROM main.activities a, report_filter f
WHERE (f.lo='' OR a.completed_on>=f.lo)
AND (f.hi='' OR a.completed_on<=f.hi)
AND ((f.cert='' AND (f.provider='' OR instr(text_fold(a.provider),f.provider)>0)
    AND (f.status='' OR instr(text_fold(a.status),f.status)>0))
OR EXISTS (
    SELECT 1 FROM report_activity_links l JOIN main.certifications c ON c.id=l.certification_id
    WHERE l.activity_id=a.id AND (f.cert='' OR instr(text_fold(c.title),f.cert)>0)
    AND (f.provider='' OR instr(text_fold(c.provider),f.provider)>0 OR instr(text_fold(a.provider),f.provider)>0)
    AND (f.status='' OR instr(text_fold(a.status),f.status)>0 OR instr(text_fold(l.claim_status),f.status)>0)
));

CREATE TEMP VIEW fee_obligations AS
SELECT fee.* FROM main.fee_obligations fee,report_filter f
WHERE (f.cert='' AND f.provider='') OR EXISTS (
    SELECT 1 FROM certifications c WHERE EXISTS(SELECT 1 FROM main.fee_certifications l WHERE l.fee_id=fee.id AND l.certification_id=c.id)
    OR EXISTS(SELECT 1 FROM main.renewal_cycles r WHERE r.id=fee.cycle_id AND r.certification_id=c.id)
);

CREATE TEMP VIEW fee_payments AS
SELECT p.* FROM main.fee_payments p JOIN fee_obligations fee ON fee.id=p.fee_id,report_filter f
WHERE (f.lo='' OR p.paid_on>=f.lo) AND (f.hi='' OR p.paid_on<=f.hi);
