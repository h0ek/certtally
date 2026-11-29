use certtally_core::templates::{AnnualPeriod, Template, TemplateData, TemplatePack};
use certtally_storage::{
    claims::{ClaimChange, ClaimStatus},
    fees::{Fee, Payment},
    renewal::CycleInput,
    reports::{ReportSnapshot, ReportTable},
    requirements::CategoryChange,
    ActivityRecord, CertificationRecord, Workspace,
};

fn template() -> Template {
    let mut template = TemplatePack::from_json(include_bytes!(
        "../../../templates/examples/example-pack.json"
    ))
    .unwrap()
    .templates
    .remove(0);
    if let TemplateData::Certification {
        requirements: Some(requirements),
        ..
    } = &mut template.data
    {
        requirements.credit_unit = Some("CPE".into());
        requirements.cycle_minimum_milli = Some(10_000);
        requirements.annual_minimum_milli = Some(5_000);
        requirements.annual_period = AnnualPeriod::CalendarYear;
    } else {
        panic!("expected example certification requirements");
    }
    template
}

fn dates(start: &str, end: &str) -> CycleInput {
    CycleInput {
        starts_on: start.into(),
        ends_on: end.into(),
        notes: None,
    }
}

fn cert(workspace: &mut Workspace, name: &str, start: &str, end: &str) -> (String, String) {
    let cert = workspace
        .create_certification(CertificationRecord {
            title: name.into(),
            kind: "renewable".into(),
            issued_on: Some(start.into()),
            expires_on: Some(end.into()),
            ..Default::default()
        })
        .unwrap();
    workspace
        .record_cycle(&cert.id, &dates(start, end), true, Some(&template()))
        .unwrap();
    let cycle = workspace.renewal_cycles(&cert.id).unwrap().remove(0);
    (cert.id, cycle.id)
}

fn course(workspace: &Workspace) -> ActivityRecord {
    workspace
        .create_activity_checked(ActivityRecord {
            title: "Audit example completed course".into(),
            kind: "course".into(),
            status: "completed".into(),
            completed_on: Some("2025-11-01".into()),
            hours_milli: Some(2_345),
            official_credit_milli: Some(7_125),
            official_credit_unit: Some("CPE".into()),
            evidence_required: Some(true),
            ..Default::default()
        })
        .unwrap()
}

fn table<'a>(report: &'a ReportSnapshot, name: &str) -> &'a ReportTable {
    report
        .tables
        .iter()
        .find(|table| table.name == name)
        .unwrap()
}

#[test]
fn early_confirmation_keeps_the_previous_cycle_visible_until_its_end() {
    let root = tempfile::tempdir().unwrap();
    let mut w = Workspace::open_default(root.path()).unwrap();
    let (cert, old) = cert(
        &mut w,
        "Audit example early renewal",
        "2025-01-01",
        "2025-12-31",
    );
    let a = course(&w);
    w.change_claim(
        &cert,
        &old,
        "2025-11-02",
        ClaimChange::Create {
            activity_id: a.id,
            amount_milli: 7_125,
            status: ClaimStatus::Accepted,
        },
    )
    .unwrap();
    let before = w.report_snapshot("2025-11-20", None, true).unwrap();
    assert_eq!(
        table(&before, "Renewal readiness").rows[0][3].as_deref(),
        Some(old.as_str())
    );
    w.record_renewal(
        &cert,
        &old,
        &dates("2026-01-01", "2026-12-31"),
        "renewed",
        "2025-11-10",
        Some(&template()),
    )
    .unwrap();
    let after = w.report_snapshot("2025-11-20", None, true).unwrap();
    let row = &table(&after, "Renewal readiness").rows[0];
    eprintln!(
        "as-of 2025-11-20 cycle={:?}, accepted={:?}, check={:?}",
        row[3], row[6], row[8]
    );
    assert_eq!(
        row[3].as_deref(),
        Some(old.as_str()),
        "the previous cycle still covers 2025-11-20"
    );
    assert_eq!(row[6].as_deref(), Some("7.125"));
}

#[test]
fn actual_renewal_confirmation_in_the_future_is_rejected_without_changes() {
    let root = tempfile::tempdir().unwrap();
    let mut w = Workspace::open_default(root.path()).unwrap();
    let (cert, old) = cert(
        &mut w,
        "Audit example future confirmation",
        "2025-01-01",
        "2026-12-31",
    );
    let result = w.record_renewal(
        &cert,
        &old,
        &dates("2027-01-01", "2099-12-31"),
        "renewed",
        "2099-01-01",
        Some(&template()),
    );
    let cert_expiry = w.certification(&cert).unwrap().unwrap().expires_on;
    eprintln!("future mutation result={result:?}, expiry={cert_expiry:?}");
    assert!(result.is_err(), "actual future confirmation was stored");
    assert_eq!(cert_expiry.as_deref(), Some("2026-12-31"));
}

#[test]
fn a_persisted_suggestion_cannot_be_accepted_after_activity_is_now_planned() {
    let root = tempfile::tempdir().unwrap();
    let mut w = Workspace::open_default(root.path()).unwrap();
    let (cert, cycle) = cert(
        &mut w,
        "Audit example stale suggestion",
        "2025-01-01",
        "2025-12-31",
    );
    let mut a = course(&w);
    let ledger = w
        .change_claim(
            &cert,
            &cycle,
            "2025-11-20",
            ClaimChange::Create {
                activity_id: a.id.clone(),
                amount_milli: 7_125,
                status: ClaimStatus::Suggested,
            },
        )
        .unwrap();
    let claim = &ledger.claims[0];
    a.status = "planned".into();
    a.completed_on = None;
    w.update_activity_checked(&a).unwrap();
    assert!(w
        .cycle_credit_preview(&cert, &cycle, "2025-11-20")
        .unwrap()
        .candidates
        .is_empty());
    let result = w.change_claim(
        &cert,
        &cycle,
        "2025-11-20",
        ClaimChange::Correct {
            claim_id: claim.id.clone(),
            previous_amount_milli: 7_125,
            previous_status: ClaimStatus::Suggested,
            amount_milli: 7_125,
            status: ClaimStatus::Accepted,
            reason: "Audit synthetic correction".into(),
        },
    );
    let total = w
        .requirements_report(&cert, &cycle, "2025-11-20")
        .unwrap()
        .accepted_milli;
    eprintln!(
        "promotion of stale suggestion succeeds={}, accepted milli={total}",
        result.is_ok()
    );
    assert!(
        result.is_err() || total == 0,
        "planned activity became accepted based on stale suggestion"
    );
}

#[test]
fn payment_only_activity_evidence_has_consistent_dashboard_and_readiness_counts() {
    let root = tempfile::tempdir().unwrap();
    let mut w = Workspace::open_default(root.path()).unwrap();
    let (cert, cycle) = cert(&mut w, "Audit example evidence", "2025-01-01", "2025-12-31");
    let a = course(&w);
    let file = root.path().join("synthetic-proof.txt");
    std::fs::write(&file, "Synthetic payment proof").unwrap();
    w.attach_evidence_with_type("activity", &a.id, &file, "payment")
        .unwrap();
    w.change_claim(
        &cert,
        &cycle,
        "2025-11-20",
        ClaimChange::Create {
            activity_id: a.id,
            amount_milli: 7_125,
            status: ClaimStatus::Accepted,
        },
    )
    .unwrap();
    let report = w.report_snapshot("2025-11-20", None, true).unwrap();
    let overview = table(&report, "Overview")
        .rows
        .iter()
        .find(|row| row[0].as_deref() == Some("Required evidence missing"))
        .unwrap()[1]
        .as_deref();
    let readiness = table(&report, "Renewal readiness").rows[0][11].as_deref();
    eprintln!("dashboard missing required evidence={overview:?}; renewal readiness missing required proof={readiness:?}");
    assert_eq!(
        overview, readiness,
        "same singleton activity treated differently across two dashboard views"
    );
}

#[test]
fn independent_totals_count_one_course_and_keep_money_in_two_units() {
    let root = tempfile::tempdir().unwrap();
    let mut w = Workspace::open_default(root.path()).unwrap();
    let (first_cert, first_cycle) = cert(
        &mut w,
        "Audit first certificate",
        "2025-01-01",
        "2025-12-31",
    );
    let (second_cert, second_cycle) = cert(
        &mut w,
        "Audit second certificate",
        "2025-01-01",
        "2025-12-31",
    );
    let a = course(&w);
    for (cert, cycle) in [(&first_cert, &first_cycle), (&second_cert, &second_cycle)] {
        w.change_claim(
            cert,
            cycle,
            "2025-11-20",
            ClaimChange::Create {
                activity_id: a.id.clone(),
                amount_milli: 7_125,
                status: ClaimStatus::Accepted,
            },
        )
        .unwrap();
        let report = w.requirements_report(cert, cycle, "2025-11-20").unwrap();
        assert_eq!(report.accepted_milli, 7_125);
        assert_eq!(report.annual.windows[0].target_milli, 5_000);
        assert_eq!(report.annual.windows[0].status, "target_met");
    }
    for (currency, exponent, amount_minor) in [("USD", 2, 1337), ("JPY", 0, 500)] {
        let fee = w
            .save_fee(Fee {
                id: String::new(),
                title: format!("Audit {currency} fee"),
                due_on: None,
                amount_minor: Some(amount_minor),
                currency: currency.into(),
                exponent,
                cycle_id: None,
                notes: None,
                waived: false,
                certification_ids: vec![first_cert.clone(), second_cert.clone()],
            })
            .unwrap();
        w.save_payment(Payment {
            id: String::new(),
            fee_id: fee,
            paid_on: "2025-11-01".into(),
            amount_minor,
            reference: None,
            notes: None,
        })
        .unwrap();
    }
    let report = w.report_snapshot("2025-11-20", Some(2025), false).unwrap();
    assert_eq!(
        table(&report, "Learning by year").rows[0],
        vec![
            Some("2025".into()),
            Some("1".into()),
            Some("2.345".into()),
            Some("0".into())
        ]
    );
    assert_eq!(
        table(&report, "Learning credits by unit").rows[0],
        vec![Some("CPE".into()), Some("1".into()), Some("7.125".into())]
    );
    let filtered = w
        .filtered_report(
            "2025-11-20",
            Some(2025),
            &certtally_storage::reports::ReportFilters {
                certification: "Audit first".into(),
                from: "2025-11-01".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        table(&filtered, "Learning by year").rows,
        table(&report, "Learning by year").rows
    );
    assert_eq!(
        table(&filtered, "Spending by year and currency").rows,
        table(&report, "Spending by year and currency").rows
    );
    let empty = w
        .filtered_report(
            "2025-11-20",
            Some(2025),
            &certtally_storage::reports::ReportFilters {
                certification: "Missing".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(table(&empty, "Spending by year and currency")
        .rows
        .is_empty());
    assert!(table(&empty, "Learning by year").rows.is_empty());
    let spending = &table(&report, "Spending by year and currency").rows;
    assert_eq!(
        spending[0],
        vec![
            Some("2025".into()),
            Some("JPY".into()),
            Some("0".into()),
            Some("500".into()),
            Some("1".into())
        ]
    );
    assert_eq!(
        spending[1],
        vec![
            Some("2025".into()),
            Some("USD".into()),
            Some("2".into()),
            Some("13.37".into()),
            Some("1".into())
        ]
    );
}

#[test]
fn a_historical_cycle_can_be_corrected_with_unknown_current_expiry() {
    let root = tempfile::tempdir().unwrap();
    let mut w = Workspace::open_default(root.path()).unwrap();
    let cert = w
        .create_certification(CertificationRecord {
            title: "Audit example unknown expiry".into(),
            kind: "renewable".into(),
            issued_on: Some("2022-01-01".into()),
            expires_on: None,
            ..Default::default()
        })
        .unwrap();
    w.record_cycle(
        &cert.id,
        &dates("2022-01-01", "2024-12-31"),
        false,
        Some(&template()),
    )
    .unwrap();
    let cycle = w.renewal_cycles(&cert.id).unwrap().remove(0);
    let result = w.correct_cycle_dates(
        &cert.id,
        &cycle.id,
        &certtally_storage::renewal::correction::CorrectionInput {
            previous_starts_on: "2022-01-01".into(),
            previous_ends_on: "2024-12-31".into(),
            starts_on: "2022-01-01".into(),
            ends_on: "2024-12-30".into(),
            reason: "Verify a corrected unambiguous historical date".into(),
        },
    );
    eprintln!("historical correction with unknown expiry: {result:?}");
    assert!(
        result.is_ok(),
        "a known historical end does not require a known current expiry"
    );
}

#[test]
fn claims_and_category_configuration_on_archived_certificates_are_read_only() {
    let root = tempfile::tempdir().unwrap();
    let mut w = Workspace::open_default(root.path()).unwrap();
    let (cert, cycle) = cert(
        &mut w,
        "Audit example archived certification",
        "2025-01-01",
        "2025-12-31",
    );
    let mut a = course(&w);
    let claim = w
        .change_claim(
            &cert,
            &cycle,
            "2025-11-20",
            ClaimChange::Create {
                activity_id: a.id.clone(),
                amount_milli: 7_125,
                status: ClaimStatus::Accepted,
            },
        )
        .unwrap()
        .claims
        .remove(0);
    let cap = w
        .change_category_cap(
            &cert,
            &cycle,
            "2025-11-20",
            CategoryChange::Save {
                id: None,
                label: "Training".into(),
                maximum_milli: 5_000,
            },
        )
        .unwrap()
        .caps
        .remove(0);
    a.official_credit_milli = Some(6_000);
    w.update_activity_checked(&a).unwrap();
    let source = w.claim_ledger(&cert, &cycle).unwrap().claims[0]
        .changed_source
        .clone()
        .unwrap();
    let other = course(&w);
    let mut archived = w.certification(&cert).unwrap().unwrap();
    archived.archived = true;
    assert!(w.update_certification(&archived).unwrap());
    for change in [
        ClaimChange::Create {
            activity_id: other.id,
            amount_milli: 1_000,
            status: ClaimStatus::Suggested,
        },
        ClaimChange::ReviewSource {
            claim_id: claim.id.clone(),
            expected_source: source.clone(),
        },
        ClaimChange::Correct {
            claim_id: claim.id.clone(),
            previous_amount_milli: 7_125,
            previous_status: ClaimStatus::Accepted,
            amount_milli: 6_000,
            status: ClaimStatus::Accepted,
            reason: "Correct the accepted quantity".into(),
        },
    ] {
        assert_eq!(
            w.change_claim(&cert, &cycle, "2025-11-20", change)
                .unwrap_err(),
            "This renewal cycle is read-only."
        );
    }
    for change in [
        CategoryChange::Save {
            id: None,
            label: "New cap".into(),
            maximum_milli: 1_000,
        },
        CategoryChange::Save {
            id: Some(cap.id.clone()),
            label: "Changed cap".into(),
            maximum_milli: 1_000,
        },
        CategoryChange::Remove { id: cap.id.clone() },
        CategoryChange::Assign {
            claim_id: claim.id,
            cap_id: Some(cap.id.clone()),
        },
    ] {
        assert_eq!(
            w.change_category_cap(&cert, &cycle, "2025-11-20", change)
                .unwrap_err(),
            "This renewal cycle is read-only."
        );
    }
    let ledger = w.claim_ledger(&cert, &cycle).unwrap();
    assert_eq!(ledger.claims.len(), 1);
    assert_eq!(ledger.totals.accepted, 7_125);
    assert_eq!(
        ledger.claims[0].changed_source.as_deref(),
        Some(source.as_str())
    );
    let requirements = w.requirements_report(&cert, &cycle, "2025-11-20").unwrap();
    assert_eq!(requirements.caps.len(), 1);
    assert_eq!(requirements.caps[0].id, cap.id);
    assert_eq!(requirements.caps[0].label, "Training");
    assert_eq!(requirements.caps[0].maximum_milli, 5_000);
    assert!(requirements.assignments.is_empty());
}

#[test]
fn isc2_overlap_allows_review_in_both_cycles_but_counts_a_claim_only_once() {
    let root = tempfile::tempdir().unwrap();
    let mut w = Workspace::open_default(root.path()).unwrap();
    let certification = w
        .create_certification(CertificationRecord {
            title: "Two ISC2 cycles with overlapping credit eligibility".into(),
            kind: "renewable".into(),
            issued_on: Some("2023-01-01".into()),
            expires_on: Some("2025-12-31".into()),
            ..Default::default()
        })
        .unwrap();
    let pack = TemplatePack::from_json(include_bytes!(
        "../../../templates/certifications/provider-starter-pack.json"
    ))
    .unwrap();
    let template = pack
        .templates
        .iter()
        .find(|t| t.id == "isc2.cissp")
        .unwrap();
    w.record_cycle(
        &certification.id,
        &dates("2023-01-01", "2025-12-31"),
        true,
        Some(template),
    )
    .unwrap();
    let old = w.renewal_cycles(&certification.id).unwrap().remove(0).id;
    w.record_renewal(
        &certification.id,
        &old,
        &dates("2026-01-01", "2028-12-31"),
        "renewed",
        "2026-01-01",
        Some(template),
    )
    .unwrap();
    let new = w.renewal_cycles(&certification.id).unwrap().remove(0).id;
    let (other_cert, other_cycle) = cert(&mut w, "Another credential", "2026-01-01", "2028-12-31");
    let activity = |day: &str| {
        w.create_activity_checked(ActivityRecord {
            title: format!("Training completed on {day}"),
            kind: "course".into(),
            status: "completed".into(),
            completed_on: Some(day.into()),
            official_credit_milli: Some(2_000),
            official_credit_unit: Some("CPE".into()),
            ..Default::default()
        })
        .unwrap()
    };
    let last_day = activity("2026-03-31");
    let outside = activity("2026-04-01");
    let as_of = "2026-04-01";
    let eligible = |cycle: &str| {
        let mut ids = w
            .cycle_credit_preview(&certification.id, cycle, as_of)
            .unwrap()
            .candidates
            .into_iter()
            .map(|candidate| candidate.activity_id)
            .collect::<Vec<_>>();
        ids.sort();
        ids
    };
    assert_eq!(eligible(&old), vec![last_day.id.clone()]);
    let mut both = vec![last_day.id.clone(), outside.id];
    both.sort();
    assert_eq!(eligible(&new), both);

    let create = |status| ClaimChange::Create {
        activity_id: last_day.id.clone(),
        amount_milli: 2_000,
        status,
    };
    let change = |cycle, change| w.change_claim(&certification.id, cycle, as_of, change);
    let correct = |claim_id: &str, previous_status, status| ClaimChange::Correct {
        claim_id: claim_id.into(),
        previous_amount_milli: 2_000,
        previous_status,
        amount_milli: 2_000,
        status,
        reason: "Issuer credit allocation updated".into(),
    };
    let overlap_error =
        "These credits are already submitted or accepted in another cycle of this certification.";
    let old_claim = change(&old, create(ClaimStatus::Submitted))
        .unwrap()
        .claims
        .remove(0);
    for status in [ClaimStatus::Submitted, ClaimStatus::Accepted] {
        assert_eq!(change(&new, create(status)).unwrap_err(), overlap_error);
    }
    let new_claim = change(&new, create(ClaimStatus::Suggested))
        .unwrap()
        .claims
        .remove(0);
    for status in [ClaimStatus::Submitted, ClaimStatus::Accepted] {
        assert_eq!(
            change(&new, correct(&new_claim.id, ClaimStatus::Suggested, status)).unwrap_err(),
            overlap_error
        );
    }
    change(
        &old,
        correct(&old_claim.id, ClaimStatus::Submitted, ClaimStatus::Rejected),
    )
    .unwrap();
    let ledger = change(
        &new,
        correct(&new_claim.id, ClaimStatus::Suggested, ClaimStatus::Accepted),
    )
    .unwrap();
    assert_eq!(ledger.totals.accepted, 2_000);
    assert_eq!(
        change(
            &old,
            correct(&old_claim.id, ClaimStatus::Rejected, ClaimStatus::Submitted)
        )
        .unwrap_err(),
        overlap_error
    );
    assert_eq!(
        w.claim_ledger(&certification.id, &old)
            .unwrap()
            .totals
            .rejected,
        2_000
    );
    assert_eq!(
        w.change_claim(
            &other_cert,
            &other_cycle,
            as_of,
            create(ClaimStatus::Accepted)
        )
        .unwrap()
        .totals
        .accepted,
        2_000
    );
}

#[test]
fn isc2_credit_on_last_grace_day_can_be_recorded_against_expired_cycle() {
    let root = tempfile::tempdir().unwrap();
    let mut w = Workspace::open_default(root.path()).unwrap();
    let cert = w
        .create_certification(CertificationRecord {
            title: "Audit example ISC2 CISSP".into(),
            kind: "renewable".into(),
            issued_on: Some("2023-01-01".into()),
            expires_on: Some("2025-12-31".into()),
            ..Default::default()
        })
        .unwrap();
    let pack = TemplatePack::from_json(include_bytes!(
        "../../../templates/certifications/provider-starter-pack.json"
    ))
    .unwrap();
    let template = pack
        .templates
        .iter()
        .find(|tpl| tpl.id == "isc2.cissp")
        .unwrap();
    w.record_cycle(
        &cert.id,
        &dates("2023-01-01", "2025-12-31"),
        true,
        Some(template),
    )
    .unwrap();
    let cycle = w.renewal_cycles(&cert.id).unwrap().remove(0);
    let a = w
        .create_activity_checked(ActivityRecord {
            title: "Audit example training finished in ISC2 grace period".into(),
            kind: "course".into(),
            status: "completed".into(),
            completed_on: Some("2026-03-31".into()),
            official_credit_milli: Some(2_000),
            official_credit_unit: Some("CPE".into()),
            ..Default::default()
        })
        .unwrap();
    let preview = w
        .cycle_credit_preview(&cert.id, &cycle.id, "2026-03-31")
        .unwrap();
    assert_eq!(preview.credit_ends_on, "2026-03-31");
    let result = w.change_claim(
        &cert.id,
        &cycle.id,
        "2026-03-31",
        ClaimChange::Create {
            activity_id: a.id.clone(),
            amount_milli: 2_000,
            status: ClaimStatus::Accepted,
        },
    );
    eprintln!("CISSP cycle expired 2025-12-31; 90th-day candidate count={}, storing issuer-confirmed credit={:?}", preview.candidates.len(), result.as_ref().err());
    assert!(
        result.is_ok(),
        "issuer policy permits earning and submitting required CPE during the 90-day grace period"
    );
}

#[test]
fn early_completion_anchor_records_original_and_effective_dates() {
    let root = tempfile::tempdir().unwrap();
    let mut w = Workspace::open_default(root.path()).unwrap();
    let (cert, cycle) = cert(&mut w, "Early Cisco renewal", "2023-01-01", "2025-12-31");
    let pack = TemplatePack::from_json(include_bytes!(
        "../../../templates/certifications/provider-starter-pack.json"
    ))
    .unwrap();
    let tpl = pack
        .templates
        .iter()
        .find(|tpl| tpl.id == "cisco.associate")
        .unwrap();
    w.record_renewal(
        &cert,
        &cycle,
        &dates("2025-11-10", "2028-11-10"),
        "renewed",
        "2025-11-10",
        Some(tpl),
    )
    .unwrap();
    let history = w.renewal_cycles(&cert).unwrap();
    assert_eq!(
        history.iter().find(|c| c.id == cycle).unwrap().ends_on,
        "2025-11-09"
    );
    let changes = w.cycle_corrections(&cert, &cycle).unwrap();
    assert_eq!(changes[0].previous_ends_on, "2025-12-31");
    let before = w.report_snapshot("2025-11-09", None, true).unwrap();
    let after = w.report_snapshot("2025-11-10", None, true).unwrap();
    assert_eq!(
        table(&before, "Renewal readiness").rows[0][3].as_deref(),
        Some(cycle.as_str())
    );
    assert_ne!(
        table(&after, "Renewal readiness").rows[0][3].as_deref(),
        Some(cycle.as_str())
    );
}

#[test]
fn ceh_cycle_and_annual_validity_are_independent() {
    let root = tempfile::tempdir().unwrap();
    let mut w = Workspace::open_default(root.path()).unwrap();
    let mut c = w
        .create_certification(CertificationRecord {
            title: "CEH".into(),
            kind: "renewable".into(),
            issued_on: Some("2023-01-01".into()),
            expires_on: Some("2023-12-31".into()),
            ..Default::default()
        })
        .unwrap();
    let pack = TemplatePack::from_json(include_bytes!(
        "../../../templates/certifications/provider-starter-pack.json"
    ))
    .unwrap();
    let tpl = pack
        .templates
        .iter()
        .find(|t| t.id == "eccouncil.ceh")
        .unwrap();
    w.record_cycle(&c.id, &dates("2023-01-01", "2025-12-31"), true, Some(tpl))
        .unwrap();
    c.expires_on = Some("2024-12-31".into());
    w.update_certification(&c).unwrap();
    let cycle = w.renewal_cycles(&c.id).unwrap().remove(0);
    w.record_renewal(
        &c.id,
        &cycle.id,
        &dates("2026-01-01", "2028-12-31"),
        "renewed",
        "2025-12-30",
        Some(tpl),
    )
    .unwrap();
    assert_eq!(
        w.certification(&c.id).unwrap().unwrap().expires_on,
        c.expires_on
    );
}

#[test]
fn isaca_revision_and_annual_classification_follow_the_effective_date() {
    let root = tempfile::tempdir().unwrap();
    let mut w = Workspace::open_default(root.path()).unwrap();
    let pack = TemplatePack::from_json(include_bytes!(
        "../../../templates/certifications/provider-starter-pack.json"
    ))
    .unwrap();
    let tpl = pack
        .templates
        .iter()
        .find(|t| t.id == "isaca.cisa" && t.revision == 3)
        .unwrap();
    let c = w
        .create_certification(CertificationRecord {
            title: "CISA".into(),
            kind: "renewable".into(),
            issued_on: Some("2023-01-01".into()),
            expires_on: Some("2029-12-31".into()),
            ..Default::default()
        })
        .unwrap();
    assert!(w
        .record_cycle(&c.id, &dates("2024-01-01", "2026-12-31"), false, Some(tpl))
        .is_err());
    w.record_cycle(&c.id, &dates("2027-01-01", "2029-12-31"), true, Some(tpl))
        .unwrap();
    let cycle = w.renewal_cycles(&c.id).unwrap().remove(0).id;
    for (label, amount) in [
        ("ECO aligned", 90000),
        ("Other professional development", 31000),
    ] {
        let a = w
            .create_activity_checked(ActivityRecord {
                title: label.into(),
                kind: "course".into(),
                status: "completed".into(),
                completed_on: Some("2027-02-01".into()),
                ..Default::default()
            })
            .unwrap();
        let claim = w
            .change_claim(
                &c.id,
                &cycle,
                "2027-02-01",
                ClaimChange::Create {
                    activity_id: a.id.clone(),
                    amount_milli: amount,
                    status: ClaimStatus::Accepted,
                },
            )
            .unwrap()
            .claims
            .into_iter()
            .find(|q| q.activity_id == a.id)
            .unwrap();
        use certtally_storage::requirements::CategoryChange;
        let cap = w
            .change_category_cap(
                &c.id,
                &cycle,
                "2027-02-01",
                CategoryChange::Save {
                    id: None,
                    label: label.into(),
                    maximum_milli: if amount == 31000 {
                        30000
                    } else {
                        9007199254740991
                    },
                },
            )
            .unwrap()
            .caps
            .into_iter()
            .find(|x| x.label == label)
            .unwrap();
        w.change_category_cap(
            &c.id,
            &cycle,
            "2027-02-01",
            CategoryChange::Assign {
                claim_id: claim.id,
                cap_id: Some(cap.id),
            },
        )
        .unwrap();
    }
    let report = w.requirements_report(&c.id, &cycle, "2027-02-01").unwrap();
    assert_eq!(report.annual.windows[0].accepted_milli, 90000);
    let groups = report.group_progress.unwrap();
    assert_eq!((groups.group_a_milli, groups.group_b_milli), (90000, 30000));
}

#[test]
fn membership_grace_uses_the_invoice_due_date_across_shared_credentials() {
    let root = tempfile::tempdir().unwrap();
    let mut w = Workspace::open_default(root.path()).unwrap();
    let (a, _) = cert(&mut w, "One", "2025-01-01", "2025-12-31");
    let (b, _) = cert(&mut w, "Two", "2025-01-01", "2025-12-31");
    let schedule = certtally_storage::fees::AnnualFeeSchedule {
        title: "Membership fee".into(),
        first_due_on: "2025-03-15".into(),
        years: 1,
        amount_minor: Some(13500),
        currency: "USD".into(),
        exponent: 2,
        certification_ids: vec![a, b],
        notes: None,
    };
    assert_eq!(w.save_membership_schedule(schedule, true).unwrap(), 1);
    let fees = w.fees(None).unwrap();
    assert_eq!(fees.len(), 1);
    assert_eq!(fees[0].amf_grace_ends_on.as_deref(), Some("2025-06-13"));
}

#[test]
fn giac_cross_credential_limits_count_distinct_certifications() {
    use certtally_storage::requirements::CategoryChange;
    let root = tempfile::tempdir().unwrap();
    let mut w = Workspace::open_default(root.path()).unwrap();
    let pack = TemplatePack::from_json(include_bytes!(
        "../../../templates/certifications/provider-starter-pack.json"
    ))
    .unwrap();
    let tpl = pack
        .templates
        .iter()
        .find(|t| t.id == "giac.standard-renewal")
        .unwrap();
    let activity = course(&w);
    let mut first = None;
    for i in 0..4 {
        let c = w
            .create_certification(CertificationRecord {
                title: format!("G{i}"),
                kind: "renewable".into(),
                issued_on: Some("2023-01-01".into()),
                expires_on: Some("2026-12-31".into()),
                ..Default::default()
            })
            .unwrap();
        w.record_cycle(&c.id, &dates("2023-01-01", "2026-12-31"), true, Some(tpl))
            .unwrap();
        let cycle = w.renewal_cycles(&c.id).unwrap().remove(0).id;
        let claim = w
            .change_claim(
                &c.id,
                &cycle,
                "2025-12-01",
                ClaimChange::Create {
                    activity_id: activity.id.clone(),
                    amount_milli: 1000,
                    status: ClaimStatus::Accepted,
                },
            )
            .unwrap()
            .claims
            .remove(0)
            .id;
        let cap = w
            .change_category_cap(
                &c.id,
                &cycle,
                "2025-12-01",
                CategoryChange::Save {
                    id: None,
                    label: "Other Industry Training".into(),
                    maximum_milli: 18000,
                },
            )
            .unwrap()
            .caps
            .remove(0);
        w.change_category_cap(
            &c.id,
            &cycle,
            "2025-12-01",
            CategoryChange::Assign {
                claim_id: claim,
                cap_id: Some(cap.id),
            },
        )
        .unwrap();
        first.get_or_insert((c.id, cycle));
    }
    let (cert, cycle) = first.unwrap();
    let report = w.requirements_report(&cert, &cycle, "2025-12-01").unwrap();
    assert_eq!(report.cross_credential_excess.len(), 1);
    assert_eq!(
        (
            report.cross_credential_excess[0].credentials,
            report.cross_credential_excess[0].maximum
        ),
        (4, 3)
    );
}

#[test]
fn changed_source_amount_needs_explicit_review_before_promotion() {
    let root = tempfile::tempdir().unwrap();
    let mut workspace = Workspace::open_default(root.path()).unwrap();
    let (cert, cycle) = cert(&mut workspace, "Changed amount", "2025-01-01", "2025-12-31");
    let mut activity = course(&workspace);
    let claim = workspace
        .change_claim(
            &cert,
            &cycle,
            "2025-11-20",
            ClaimChange::Create {
                activity_id: activity.id.clone(),
                amount_milli: 7125,
                status: ClaimStatus::Suggested,
            },
        )
        .unwrap()
        .claims
        .remove(0);
    activity.official_credit_milli = Some(2125);
    workspace.update_activity_checked(&activity).unwrap();
    let correct = || ClaimChange::Correct {
        claim_id: claim.id.clone(),
        previous_amount_milli: 7125,
        previous_status: ClaimStatus::Suggested,
        amount_milli: 2125,
        status: ClaimStatus::Accepted,
        reason: "Correct award quantity".into(),
    };
    assert!(workspace
        .change_claim(&cert, &cycle, "2025-11-20", correct())
        .is_err());
    let stale = workspace
        .claim_ledger(&cert, &cycle)
        .unwrap()
        .claims
        .remove(0)
        .changed_source
        .unwrap();
    activity.hours_milli = Some(2300);
    workspace.update_activity_checked(&activity).unwrap();
    let review = |expected| ClaimChange::ReviewSource {
        claim_id: claim.id.clone(),
        expected_source: expected,
    };
    assert!(workspace
        .change_claim(&cert, &cycle, "2025-11-20", review(stale))
        .is_err());
    let updated = workspace
        .claim_ledger(&cert, &cycle)
        .unwrap()
        .claims
        .remove(0)
        .changed_source
        .unwrap();
    workspace
        .change_claim(&cert, &cycle, "2025-11-20", review(updated))
        .unwrap();
    assert_eq!(
        workspace
            .change_claim(&cert, &cycle, "2025-11-20", correct())
            .unwrap()
            .totals
            .accepted,
        2125
    );
}

#[test]
fn report_combines_filters_on_one_certification_and_uses_unicode_and_completion_dates() {
    use certtally_storage::reports::ReportFilters;
    let root = tempfile::tempdir().unwrap();
    let mut w = Workspace::open_default(root.path()).unwrap();
    let (first, cf) = cert(&mut w, "ŁÓDŹ", "2025-01-01", "2025-12-31");
    let (other, co) = cert(&mut w, "Other", "2025-01-01", "2025-12-31");
    let db = rusqlite::Connection::open(w.database_path()).unwrap();
    db.execute(
        "UPDATE certifications SET provider='ŁÓDŹ' WHERE id=?1",
        [&first],
    )
    .unwrap();
    db.execute(
        "UPDATE certifications SET provider='Other' WHERE id=?1",
        [&other],
    )
    .unwrap();
    let activity = course(&w);
    for (id, cycle, status) in [
        (&first, &cf, ClaimStatus::Rejected),
        (&other, &co, ClaimStatus::Accepted),
    ] {
        w.change_claim(
            id,
            cycle,
            "2025-11-20",
            ClaimChange::Create {
                activity_id: activity.id.clone(),
                amount_milli: 7125,
                status,
            },
        )
        .unwrap();
    }
    w.create_activity_checked(ActivityRecord {
        title: "Planned".into(),
        status: "planned".into(),
        kind: "course".into(),
        started_on: Some("2025-11-01".into()),
        ..Default::default()
    })
    .unwrap();
    let filter = |provider: &str, status: &str, day: &str| {
        let report = w
            .filtered_report(
                "2025-11-20",
                None,
                &ReportFilters {
                    provider: provider.into(),
                    status: status.into(),
                    from: day.into(),
                    to: day.into(),
                    ..Default::default()
                },
            )
            .unwrap();
        let activities = table(&report, "Activities").rows.len();
        assert_eq!(
            table(&report, "Learning by category")
                .rows
                .iter()
                .map(|r| r[1].as_ref().unwrap().parse::<usize>().unwrap())
                .sum::<usize>(),
            activities
        );
        activities
    };
    assert_eq!(filter("łódź", "rejected", ""), 1);
    assert_eq!(filter("łódź", "accepted", ""), 0);
    assert_eq!(filter("other", "accepted", ""), 1);
    assert_eq!(filter("", "", "2025-11-01"), 1);
}

#[test]
fn planned_and_completed_dates_cover_all_supported_learning_kinds() {
    let root = tempfile::tempdir().unwrap();
    let w = Workspace::open_default(root.path()).unwrap();
    let kinds = [
        "course",
        "training",
        "conference",
        "learning_path",
        "lab",
        "exam",
        "workshop",
        "webinar",
        "publication",
        "teaching",
        "self_study",
        "work_experience",
        "custom",
    ];
    for kind in kinds {
        for status in ["planned", "completed", "unknown"] {
            let record = ActivityRecord {
                title: format!("{kind} {status}"),
                kind: kind.into(),
                status: status.into(),
                started_on: Some("2024-02-28".into()),
                completed_on: (status == "completed").then(|| "2024-02-29".into()),
                ..Default::default()
            };
            let saved = w.create_activity_checked(record.clone()).unwrap();
            assert_eq!(w.activity(&saved.id).unwrap().unwrap(), saved);
            for invalid in ["2024-02-27", "2025-02-29"] {
                let mut edit = saved.clone();
                edit.completed_on = Some(invalid.into());
                assert!(w.update_activity_checked(&edit).is_err());
            }
            if status == "planned" {
                let mut edit = saved.clone();
                edit.completed_on = Some("2024-02-29".into());
                assert!(w.update_activity_checked(&edit).is_err());
            }
        }
    }
    let future = ActivityRecord {
        title: "Future study".into(),
        kind: "course".into(),
        status: "completed".into(),
        completed_on: Some("2030-03-01".into()),
        hours_milli: Some(6000),
        ..Default::default()
    };
    w.create_activity_checked(future).unwrap();
    let report = w.report_snapshot("2026-11-27", None, false).unwrap();
    assert_eq!(table(&report, "Learning by year").rows.len(), 1);
    assert_eq!(
        table(&report, "Learning by year").rows[0][1].as_deref(),
        Some("13")
    );
}

#[test]
fn interrupted_sqlite_migration_rolls_back_identity_schema_and_user_rows() {
    let root = tempfile::tempdir().unwrap();
    let id = certtally_storage::DEFAULT_WORKSPACE_ID;
    let directory = root.path().join("workspaces").join(id);
    std::fs::create_dir_all(directory.join("evidence")).unwrap();
    let path = directory.join("certtally.db");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(include_str!("../src/schema_v1.sql"))
        .unwrap();
    db.pragma_update(None, "application_id", 0x4354_544c_i64)
        .unwrap();
    db.pragma_update(None, "user_version", 1).unwrap();
    db.execute(
        "INSERT INTO workspace_metadata VALUES(1,?1,'Preserve')",
        [id],
    )
    .unwrap();
    db.execute_batch(
        "INSERT INTO categories VALUES(22,'Existing'); CREATE TABLE activities(dummy TEXT);",
    )
    .unwrap();
    drop(db);
    assert!(Workspace::open_default(root.path()).is_err());
    let db = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        db.query_row("SELECT name FROM categories WHERE id=22", [], |r| r
            .get::<_, String>(0))
            .unwrap(),
        "Existing"
    );
    assert_eq!(
        db.query_row("SELECT workspace_id FROM workspace_metadata", [], |r| {
            r.get::<_, String>(0)
        })
        .unwrap(),
        id
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name='renewal_programs'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    assert_eq!(
        db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
}

#[test]
fn voiding_early_renewal_restores_previous_expiry_preserves_history_and_allows_exact_dates() {
    use certtally_storage::renewal::correction::VoidInput;
    let root = tempfile::tempdir().unwrap();
    let mut w = Workspace::open_default(root.path()).unwrap();
    let (cert, previous) = cert(&mut w, "Void regression", "2023-01-01", "2025-12-31");
    let pack = TemplatePack::from_json(include_bytes!(
        "../../../templates/certifications/provider-starter-pack.json"
    ))
    .unwrap();
    let cisco = pack
        .templates
        .iter()
        .find(|t| t.id == "cisco.associate")
        .unwrap();
    let next = dates("2025-11-10", "2028-11-10");
    w.record_renewal(
        &cert,
        &previous,
        &next,
        "renewed",
        "2025-11-10",
        Some(cisco),
    )
    .unwrap();
    let current = w
        .renewal_cycles(&cert)
        .unwrap()
        .into_iter()
        .find(|r| r.status == "recorded")
        .unwrap();
    let request = |reason: &str| VoidInput {
        previous_starts_on: current.starts_on.clone(),
        previous_ends_on: current.ends_on.clone(),
        previous_status: "recorded".into(),
        reason: reason.into(),
    };
    assert!(w.void_cycle(&cert, &current.id, &request(" ")).is_err());
    let result = w
        .void_cycle(
            &cert,
            &current.id,
            &request("Issuer corrected the confirmation"),
        )
        .unwrap();
    assert_eq!(result.expiry.as_deref(), Some("2025-12-31"));
    let history = w.renewal_cycles(&cert).unwrap();
    let original = history.iter().find(|r| r.id == previous).unwrap();
    assert_eq!(
        (&original.status, &original.ends_on),
        (&"recorded".to_string(), &"2025-12-31".to_string())
    );
    assert_eq!(
        history
            .iter()
            .find(|r| r.id == current.id)
            .unwrap()
            .voided
            .as_ref()
            .unwrap()
            .reason,
        "Issuer corrected the confirmation"
    );
    assert!(w.void_cycle(&cert, &current.id, &request("Again")).is_err());
    let db = rusqlite::Connection::open(w.database_path()).unwrap();
    assert!(db.execute("DELETE FROM cycle_voids", []).is_err());
    assert_eq!(w.cycle_corrections(&cert, &previous).unwrap().len(), 2);
    w.record_renewal(
        &cert,
        &previous,
        &next,
        "renewed",
        "2025-11-10",
        Some(cisco),
    )
    .unwrap();
    let history = w.renewal_cycles(&cert).unwrap();
    assert_eq!(history.iter().filter(|r| r.status == "recorded").count(), 1);
    assert_eq!(
        history.iter().filter(|r| r.ends_on == "2028-11-10").count(),
        2
    );
    let zip = root.path().join("void.zip");
    w.create_backup(&zip).unwrap();
    let copy = Workspace::restore_backup(root.path(), &zip).unwrap();
    let restored = Workspace::open_existing(root.path(), &copy.id).unwrap();
    assert_eq!(
        restored
            .renewal_cycles(&cert)
            .unwrap()
            .iter()
            .filter(|r| r.voided.is_some())
            .count(),
        1
    );
}
