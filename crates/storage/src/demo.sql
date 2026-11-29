INSERT INTO categories(id,name) VALUES (1,'Security'),(2,'Professional development');
INSERT INTO certifications(id,title,provider,kind,issued_on,expires_on,category_id,notes) VALUES
('demo-cert-a','Example Professional Certification','Example Provider','renewable',date((SELECT today FROM demo_day),'-70 months'),date((SELECT today FROM demo_day),'+2 months'),1,'Fictional demo record.'),
('demo-cert-b','Example Lifetime Certificate','Example Academy','lifetime',date((SELECT today FROM demo_day),'-4 months'),NULL,2,'Fictional demo record.'),
('demo-cert-c','Example Expired Credential','Example Academy','fixed_expiry',date((SELECT today FROM demo_day),'-25 months'),date((SELECT today FROM demo_day),'-1 month'),2,'Fictional demo record.'),
('demo-cert-d','Example Active Credential','Example Academy','fixed_expiry',date((SELECT today FROM demo_day),'-2 months'),date((SELECT today FROM demo_day),'+22 months'),2,'Fictional demo record.'),
('demo-cert-e','Example Unverified Credential','Example Academy','unknown',NULL,NULL,2,'Fictional demo record.');
INSERT INTO renewal_programs(id,name,provider) VALUES ('demo-program','Example Professional Certification','Example Provider');
INSERT INTO program_versions(id,program_id,revision,cycle_months,credit_unit,cycle_minimum_milli,annual_period,fee_cadence) VALUES ('demo-rules','demo-program',1,36,'CPE',60000,'unknown','unknown');
INSERT INTO renewal_cycles(id,certification_id,program_version_id,starts_on,ends_on,status) VALUES
('demo-cycle-old','demo-cert-a','demo-rules',date((SELECT today FROM demo_day),'-70 months'),date((SELECT today FROM demo_day),'-34 months','-1 day'),'renewed'),
('demo-cycle-current','demo-cert-a','demo-rules',date((SELECT today FROM demo_day),'-34 months'),date((SELECT today FROM demo_day),'+2 months'),'recorded');
INSERT INTO credential_events(id,certification_id,renewal_cycle_id,kind,occurred_on) VALUES ('demo-renewal','demo-cert-a','demo-cycle-current','renewed',date((SELECT today FROM demo_day),'-34 months'));
INSERT INTO activities(id,title,provider,kind,status,completed_on,hours_milli,official_credit_milli,official_credit_unit,category_id,evidence_required) VALUES
('demo-a1','Example security workshop','Example Academy','workshop','completed',date((SELECT today FROM demo_day),'-3 days'),12000,12000,'CPE',1,1),
('demo-a2','Example conference','Example Events','conference','completed',date((SELECT today FROM demo_day),'-8 days'),16000,16000,'CPE',1,1),
('demo-a3','Example webinar','Example Events','webinar','completed',date((SELECT today FROM demo_day),'-10 days'),2000,2000,'CPE',2,1),
('demo-a4','Example course','Example Academy','course','completed',date((SELECT today FROM demo_day),'-15 days'),8000,8000,'CPE',1,0),
('demo-a5','Example lab','Example Academy','lab','completed',date((SELECT today FROM demo_day),'-20 days'),3000,3000,'CPE',1,0),
('demo-a6','Example exam','Example Academy','exam','completed',date((SELECT today FROM demo_day),'-25 days'),2000,NULL,NULL,1,0),
('demo-a7','Example training','Example Academy','training','planned',NULL,NULL,NULL,NULL,1,0),
('demo-a8','Example prior-cycle study','Example Academy','self_study','completed',date((SELECT today FROM demo_day),'-40 months'),10000,10000,'CPE',2,0),
('demo-a9','Example learning path','Example Academy','learning_path','completed',date((SELECT today FROM demo_day),'-35 days'),6000,NULL,NULL,1,0),
('demo-a10','Example publication','Example Academy','publication','completed',date((SELECT today FROM demo_day),'-40 days'),NULL,NULL,NULL,2,0),
('demo-a11','Example teaching','Example Academy','teaching','completed',date((SELECT today FROM demo_day),'-45 days'),2000,NULL,NULL,2,0),
('demo-a12','Example work experience','Example Academy','work_experience','completed',date((SELECT today FROM demo_day),'-50 days'),5000,NULL,NULL,2,0),
('demo-a13','Example independent activity','Example Academy','custom','unknown',NULL,NULL,NULL,NULL,2,0);
INSERT INTO cpe_claims(id,cycle_id,activity_id,activity_title,completed_on,amount_milli,unit,status)
SELECT 'claim-'||id,'demo-cycle-current',id,title,completed_on,official_credit_milli,'CPE',CASE id WHEN 'demo-a1' THEN 'accepted' WHEN 'demo-a2' THEN 'submitted' WHEN 'demo-a3' THEN 'suggested' WHEN 'demo-a4' THEN 'rejected' ELSE 'excluded' END FROM activities WHERE id IN ('demo-a1','demo-a2','demo-a3','demo-a4','demo-a5');
INSERT INTO cpe_claims(id,cycle_id,activity_id,activity_title,completed_on,amount_milli,unit,status)
SELECT 'claim-'||id,'demo-cycle-old',id,title,completed_on,official_credit_milli,'CPE','accepted' FROM activities WHERE id='demo-a8';
INSERT INTO cycle_category_caps(id,cycle_id,label,maximum_milli) VALUES ('demo-cap','demo-cycle-current','Example training category',20000);
INSERT INTO claim_category_assignments(claim_id,cap_id) VALUES ('claim-demo-a1','demo-cap');
INSERT INTO cycle_renewal_routes(id,cycle_id,kind,activity_id,source_title,occurred_on,status)
SELECT 'demo-route','demo-cycle-current','exam',id,title,completed_on,'recorded' FROM activities WHERE id='demo-a6';
INSERT INTO fee_obligations(id,title,due_on,amount_minor,currency,exponent,cycle_id) VALUES
('demo-fee-paid','Example paid fee',date((SELECT today FROM demo_day),'-30 days'),10000,'USD',2,'demo-cycle-old'),
('demo-fee-due','Example upcoming fee',date((SELECT today FROM demo_day),'+10 days'),15000,'USD',2,'demo-cycle-current'),
('demo-fee-overdue','Example overdue shared fee',date((SELECT today FROM demo_day),'-5 days'),12000,'EUR',2,NULL),
('demo-fee-unknown','Example fee amount unknown',date((SELECT today FROM demo_day),'+15 days'),NULL,'USD',2,NULL);
INSERT INTO fee_certifications(fee_id,certification_id) VALUES ('demo-fee-paid','demo-cert-a'),('demo-fee-due','demo-cert-a'),('demo-fee-overdue','demo-cert-a'),('demo-fee-overdue','demo-cert-d'),('demo-fee-unknown','demo-cert-a');
INSERT INTO fee_payments(id,fee_id,paid_on,amount_minor) VALUES ('demo-payment-paid','demo-fee-paid',date((SELECT today FROM demo_day),'-30 days'),10000),('demo-payment-partial','demo-fee-overdue',date((SELECT today FROM demo_day),'-7 days'),3000);
