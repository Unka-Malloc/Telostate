use std::collections::BTreeMap;
use telostate::TelostateError;
use telostate::custodian::{
    AdvanceEpochRequest, ConditionInput, CreateTriadRequest, Custodian, PatchWorkingRequest,
    RecordEvidenceRequest, RewindRequest, TryCloseRequest,
};
use telostate::model::TriadStatus;
use telostate::store::Store;

fn test_custodian() -> Custodian {
    Custodian::new(Store::open_in_memory().unwrap())
}

#[test]
fn origin_is_immutable_within_epoch_and_advance_epoch_archives_cleanly() {
    let mut cust = test_custodian();
    let rec = cust
        .create_triad(CreateTriadRequest {
            telos_id: "t-epoch".into(),
            origin_summary: "HEAD=abc123; 42 unit tests green".into(),
            baseline_ref: Some("git:abc123".into()),
            invariants: vec!["42_unit_tests_green".into()],
            objective: "Ship unified runtime assembly".into(),
            conditions: vec![ConditionInput {
                condition_id: "c1".into(),
                description: "verify.sh passes".into(),
            }],
            initial_focus: None,
            max_working_slots: Some(4),
        })
        .unwrap();
    assert_eq!(rec.origin.epoch, 1);

    let dup = cust
        .create_triad(CreateTriadRequest {
            telos_id: "t-epoch".into(),
            origin_summary: "overwrite attempt".into(),
            baseline_ref: None,
            invariants: vec![],
            objective: "other".into(),
            conditions: vec![ConditionInput {
                condition_id: "c1".into(),
                description: "x".into(),
            }],
            initial_focus: None,
            max_working_slots: None,
        })
        .unwrap_err();
    assert!(matches!(dup, TelostateError::OriginImmutable(_)));

    let mut slots = BTreeMap::new();
    slots.insert("keep_key".into(), "carried_value".into());
    slots.insert("temp_key".into(), "discarded_value".into());
    cust.patch_working(PatchWorkingRequest {
        telos_id: "t-epoch".into(),
        put_slots: slots,
        ..Default::default()
    })
    .unwrap();

    let ep2 = cust
        .advance_epoch(AdvanceEpochRequest {
            telos_id: "t-epoch".into(),
            new_origin_summary: "HEAD=def456; milestone 1 sealed".into(),
            new_baseline_ref: Some("git:def456".into()),
            new_invariants: Some(vec!["60_unit_tests_green".into()]),
            updated_objective: None,
            replace_conditions: None,
            carry_slot_keys: vec!["keep_key".into()],
        })
        .unwrap();

    assert_eq!(ep2.origin.epoch, 2);
    assert_eq!(ep2.origin.baseline_ref.as_deref(), Some("git:def456"));
    assert!(ep2.working.slots.contains_key("keep_key"));
    assert!(!ep2.working.slots.contains_key("temp_key"));

    let archives = cust.store.list_archives("t-epoch").unwrap();
    assert_eq!(archives.len(), 1);
    assert_eq!(archives[0].epoch, 1);
    assert_eq!(
        archives[0].origin.baseline_ref.as_deref(),
        Some("git:abc123")
    );
}

#[test]
fn working_cache_evicts_lru_slots_and_rewinds_cleanly_to_origin() {
    let mut cust = test_custodian();
    cust.create_triad(CreateTriadRequest {
        telos_id: "t-cache".into(),
        origin_summary: "clean baseline".into(),
        baseline_ref: Some("sha:001".into()),
        invariants: vec!["builds".into()],
        objective: "refactor parser".into(),
        conditions: vec![ConditionInput {
            condition_id: "tests".into(),
            description: "parser tests green".into(),
        }],
        initial_focus: Some("step 1".into()),
        max_working_slots: Some(2),
    })
    .unwrap();

    for (k, v) in [("k1", "v1"), ("k2", "v2"), ("k3", "v3")] {
        let mut map = BTreeMap::new();
        map.insert(k.into(), v.into());
        cust.patch_working(PatchWorkingRequest {
            telos_id: "t-cache".into(),
            put_slots: map,
            ..Default::default()
        })
        .unwrap();
    }

    let blocked = cust
        .patch_working(PatchWorkingRequest {
            telos_id: "t-cache".into(),
            set_blocker: Some(Some("awaiting user decision".into())),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(blocked.status, TriadStatus::Waiting);
    assert_eq!(blocked.working.slots.len(), 2);
    assert!(!blocked.working.slots.contains_key("k1"));

    let rewound = cust
        .rewind_to_origin(RewindRequest {
            telos_id: "t-cache".into(),
            reason: "dead-end strategy polluted state".into(),
            clear_condition_evidence: false,
        })
        .unwrap();
    assert_eq!(rewound.status, TriadStatus::Active);
    assert!(rewound.working.slots.is_empty());
    assert!(rewound.working.blocker.is_none());
    assert_eq!(rewound.working.rewind_count, 1);
    assert_eq!(rewound.origin.baseline_ref.as_deref(), Some("sha:001"));
    assert_eq!(rewound.telos.objective, "refactor parser");
}

#[test]
fn closure_requires_evidence_and_no_origin_regression() {
    let mut cust = test_custodian();
    cust.create_triad(CreateTriadRequest {
        telos_id: "t-close".into(),
        origin_summary: "baseline".into(),
        baseline_ref: Some("sha:base".into()),
        invariants: vec!["core_suite_green".into()],
        objective: "add feature".into(),
        conditions: vec![
            ConditionInput {
                condition_id: "unit".into(),
                description: "unit tests pass".into(),
            },
            ConditionInput {
                condition_id: "lint".into(),
                description: "clippy clean".into(),
            },
        ],
        initial_focus: None,
        max_working_slots: None,
    })
    .unwrap();

    let premature = cust
        .try_close(TryCloseRequest {
            telos_id: "t-close".into(),
            baseline_regressed: false,
        })
        .unwrap_err();
    assert!(matches!(
        premature,
        TelostateError::UnsatisfiedConditions(_)
    ));

    let empty_ev = cust
        .record_evidence(RecordEvidenceRequest {
            telos_id: "t-close".into(),
            condition_id: "unit".into(),
            evidence_ref: "   ".into(),
            evidence_digest: None,
        })
        .unwrap_err();
    assert!(matches!(empty_ev, TelostateError::EvidenceRequired(_)));

    cust.record_evidence(RecordEvidenceRequest {
        telos_id: "t-close".into(),
        condition_id: "unit".into(),
        evidence_ref: "verify/unit-head.json".into(),
        evidence_digest: Some("sha256:1111".into()),
    })
    .unwrap();
    cust.record_evidence(RecordEvidenceRequest {
        telos_id: "t-close".into(),
        condition_id: "lint".into(),
        evidence_ref: "verify/lint-head.json".into(),
        evidence_digest: Some("sha256:2222".into()),
    })
    .unwrap();

    let regressed = cust
        .try_close(TryCloseRequest {
            telos_id: "t-close".into(),
            baseline_regressed: true,
        })
        .unwrap_err();
    assert!(matches!(regressed, TelostateError::BaselineRegression(_)));

    let closed = cust
        .try_close(TryCloseRequest {
            telos_id: "t-close".into(),
            baseline_regressed: false,
        })
        .unwrap();
    assert_eq!(closed.status, TriadStatus::Closed);
}
