WITH current_cycles AS (
    SELECT c.id AS certification_id,c.title,c.provider,r.id AS cycle_id,r.ends_on,
           p.credit_unit,p.cycle_minimum_milli,p.fee_cadence
    FROM certifications c
    LEFT JOIN renewal_cycles r ON r.certification_id=c.id AND r.status<>'superseded'
        AND ?1 BETWEEN r.starts_on AND r.ends_on
    LEFT JOIN program_versions p ON p.id=r.program_version_id
    WHERE c.kind='renewable' AND c.archived=0 AND (c.issued_on IS NULL OR c.issued_on<=?1)
), credits AS (
    SELECT q.cycle_id,
           sum(CASE WHEN q.status='accepted' THEN q.amount_milli ELSE 0 END) AS accepted,
           sum(CASE WHEN q.status IN ('suggested','submitted') THEN 1 ELSE 0 END) AS pending,
           sum(CASE WHEN q.status='accepted' AND a.evidence_required=1 AND NOT EXISTS (
               SELECT 1 FROM evidence_files e WHERE e.activity_id=a.id AND e.evidence_type<>'payment'
           ) THEN 1 ELSE 0 END) AS missing
    FROM cpe_claims q JOIN activities a ON a.id=q.activity_id
    JOIN current_cycles c ON c.cycle_id=q.cycle_id
    WHERE q.completed_on<=?1 AND q.unit=c.credit_unit
    GROUP BY q.cycle_id
), fee_paid AS (
    SELECT fee_id,sum(amount_minor) AS paid FROM fee_payments WHERE paid_on<=?1 GROUP BY fee_id
), fee_checks AS (
    SELECT c.certification_id,count(*) AS recorded,
           sum(CASE WHEN f.waived=0 AND (f.amount_minor IS NULL OR f.amount_minor>coalesce(p.paid,0)) AND f.due_on<=?1 THEN 1 ELSE 0 END) AS due_open,
           sum(CASE WHEN f.waived=0 AND (f.amount_minor IS NULL OR f.amount_minor>coalesce(p.paid,0)) AND f.due_on IS NULL THEN 1 ELSE 0 END) AS undated_open,
           sum(CASE WHEN f.waived=0 AND (f.amount_minor IS NULL OR f.amount_minor>coalesce(p.paid,0)) AND f.due_on>?1 THEN 1 ELSE 0 END) AS future_open
    FROM current_cycles c JOIN fee_obligations f ON c.cycle_id IS NOT NULL AND (
        f.cycle_id=c.cycle_id OR (f.cycle_id IS NULL AND (f.due_on IS NULL OR f.due_on<=c.ends_on)
        AND EXISTS(SELECT 1 FROM fee_certifications x WHERE x.fee_id=f.id AND x.certification_id=c.certification_id)))
    LEFT JOIN fee_paid p ON p.fee_id=f.id
    GROUP BY c.certification_id
)
SELECT c.title,c.provider,c.certification_id,c.cycle_id,c.ends_on,c.credit_unit,
       CASE WHEN c.credit_unit IS NOT NULL THEN coalesce(q.accepted,0) END,c.cycle_minimum_milli,
       CASE WHEN c.cycle_id IS NULL THEN 'No current cycle'
            WHEN c.credit_unit IS NULL OR c.cycle_minimum_milli IS NULL THEN 'Target unknown'
            WHEN coalesce(q.accepted,0)>=c.cycle_minimum_milli THEN 'Recorded target met'
            ELSE 'Below target' END,
       NULL,NULL,
       CASE WHEN c.cycle_id IS NOT NULL AND c.credit_unit IS NOT NULL THEN coalesce(q.missing,0) END,
       CASE WHEN c.cycle_id IS NULL THEN 'No current cycle'
            WHEN coalesce(f.due_open,0)>0 THEN 'Due fees need review'
            WHEN coalesce(f.undated_open,0)>0 THEN 'Undated fees need review'
            WHEN coalesce(f.future_open,0)>0 THEN 'Future fees open'
            WHEN coalesce(f.recorded,0)>0 THEN 'Recorded fees settled or waived'
            WHEN c.fee_cadence='none' THEN 'No fee in saved rules'
            ELSE 'No recorded fees; review policy' END,
       CASE WHEN c.cycle_id IS NOT NULL THEN coalesce(f.due_open,0) END,
       CASE WHEN c.cycle_id IS NOT NULL THEN coalesce(f.undated_open,0) END,
       CASE WHEN c.cycle_id IS NOT NULL THEN coalesce(f.future_open,0) END,
       CASE WHEN c.cycle_id IS NOT NULL THEN (SELECT count(*) FROM cycle_renewal_routes rr WHERE rr.cycle_id=c.cycle_id AND rr.status='confirmed' AND rr.occurred_on<=?1) END,
       CASE WHEN c.cycle_id IS NOT NULL AND c.credit_unit IS NOT NULL THEN coalesce(q.pending,0) END
FROM current_cycles c LEFT JOIN credits q ON q.cycle_id=c.cycle_id
LEFT JOIN fee_checks f ON f.certification_id=c.certification_id
ORDER BY c.ends_on IS NULL,c.ends_on,c.title,c.certification_id
LIMIT 5001
