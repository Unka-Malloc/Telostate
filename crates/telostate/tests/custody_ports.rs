use std::collections::BTreeMap;
use telostate::TelostateError;
use telostate::custodian::{
    BeginReworkRequest, ClosureJudgmentRequest, CommitGenerationRequest, ConditionInput,
    CreateTriadRequest, Custodian, PatchWorkingRequest, RecordEvidenceRequest,
    RollbackGenerationRequest, SyncActiveReworkPreconditionsRequest, TryCloseRequest,
};
use telostate::model::{ClosureDecision, TriadStatus};
use telostate::ports::{ObservationSnapshotPort, StateCustodyPort};
use telostate::store::Store;

fn test_custodian() -> Custodian {
    Custodian::new(Store::open_in_memory().unwrap())
}

fn create_triad(cust: &mut Custodian, telos_id: &str) {
    cust.create_triad(CreateTriadRequest {
        telos_id: telos_id.into(),
        origin_summary: "clean baseline".into(),
        baseline_ref: Some("git:base".into()),
        invariants: vec!["tests_green".into()],
        objective: "keep the long-running goal coherent".into(),
        conditions: vec![ConditionInput {
            condition_id: "verify".into(),
            description: "verification evidence is bound".into(),
        }],
        initial_focus: None,
        max_working_slots: Some(4),
    })
    .unwrap();
}

fn generation_request(telos_id: &str, expected_epoch: Option<u32>) -> CommitGenerationRequest {
    CommitGenerationRequest {
        telos_id: telos_id.into(),
        expected_epoch,
        new_origin_summary: "sealed next baseline".into(),
        new_baseline_ref: Some("git:next".into()),
        new_invariants: Some(vec!["tests_still_green".into()]),
        updated_objective: None,
        replace_conditions: None,
        carry_slot_keys: vec!["carry".into()],
    }
}

#[test]
fn generation_commit_is_atomic_and_epoch_checked() {
    let mut cust = test_custodian();
    create_triad(&mut cust, "t-generation");
    let mut slots = BTreeMap::new();
    slots.insert("carry".to_string(), "kept".to_string());
    slots.insert("drop".to_string(), "discarded".to_string());
    cust.patch_working(PatchWorkingRequest {
        telos_id: "t-generation".into(),
        put_slots: slots,
        ..Default::default()
    })
    .unwrap();

    let conflict = cust
        .commit_generation(generation_request("t-generation", Some(99)))
        .unwrap_err();
    assert!(matches!(
        conflict,
        TelostateError::GenerationConflict {
            expected: 99,
            actual: 1,
            ..
        }
    ));
    assert_eq!(
        cust.store.get_triad("t-generation").unwrap().origin.epoch,
        1
    );
    assert!(cust.store.list_archives("t-generation").unwrap().is_empty());

    let committed = cust
        .commit_generation(generation_request("t-generation", Some(1)))
        .unwrap();
    assert_eq!(committed.origin.epoch, 2);
    assert_eq!(committed.origin.baseline_ref.as_deref(), Some("git:next"));
    assert!(committed.working.slots.contains_key("carry"));
    assert!(!committed.working.slots.contains_key("drop"));
    assert_eq!(cust.store.list_archives("t-generation").unwrap().len(), 1);

    let mut invalid = generation_request("t-generation", Some(2));
    invalid.replace_conditions = Some(vec![]);
    let err = cust.commit_generation(invalid).unwrap_err();
    assert!(matches!(err, TelostateError::InvalidArgument(_)));
    assert_eq!(
        cust.store.get_triad("t-generation").unwrap().origin.epoch,
        2
    );
    assert_eq!(cust.store.list_archives("t-generation").unwrap().len(), 1);
}

#[test]
fn generation_rollback_is_atomic_and_epoch_checked() {
    let mut cust = test_custodian();
    create_triad(&mut cust, "t-rollback");
    let mut slots = BTreeMap::new();
    slots.insert("polluted".to_string(), "dead end".to_string());
    cust.patch_working(PatchWorkingRequest {
        telos_id: "t-rollback".into(),
        put_slots: slots,
        ..Default::default()
    })
    .unwrap();

    let rollback_req = |expected_epoch| RollbackGenerationRequest {
        telos_id: "t-rollback".into(),
        expected_epoch,
        reason: "runtime rejected the polluted attempt".into(),
        clear_condition_evidence: false,
    };
    let conflict = cust.rollback_generation(rollback_req(Some(7))).unwrap_err();
    assert!(matches!(
        conflict,
        TelostateError::GenerationConflict { .. }
    ));
    let unchanged = cust.store.get_triad("t-rollback").unwrap();
    assert_eq!(unchanged.working.rewind_count, 0);
    assert!(unchanged.working.slots.contains_key("polluted"));

    let rolled_back = cust.rollback_generation(rollback_req(Some(1))).unwrap();
    assert_eq!(rolled_back.status, TriadStatus::Active);
    assert!(rolled_back.working.slots.is_empty());
    assert_eq!(rolled_back.working.rewind_count, 1);
    assert_eq!(rolled_back.origin.epoch, 1);
    assert_eq!(
        rolled_back.telos.objective,
        "keep the long-running goal coherent"
    );
}

#[test]
fn active_rework_requires_an_active_non_terminal_triad() {
    let mut cust = test_custodian();
    create_triad(&mut cust, "t-rework");

    let begun = cust
        .begin_active_rework(BeginReworkRequest {
            telos_id: "t-rework".into(),
            expected_epoch: Some(1),
            focus: Some("repair failed verification".into()),
        })
        .unwrap();
    assert_eq!(begun.working.focus, "repair failed verification");

    cust.patch_working(PatchWorkingRequest {
        telos_id: "t-rework".into(),
        set_blocker: Some(Some("waiting on external input".into())),
        ..Default::default()
    })
    .unwrap();
    let err = cust
        .begin_active_rework(BeginReworkRequest {
            telos_id: "t-rework".into(),
            expected_epoch: None,
            focus: None,
        })
        .unwrap_err();
    assert!(matches!(
        err,
        TelostateError::ReworkPreconditionFailed { .. }
    ));
}

#[test]
fn active_rework_preconditions_gate_closure_until_evidence_is_bound() {
    let mut cust = test_custodian();
    create_triad(&mut cust, "t-rework-closure");
    cust.record_evidence(RecordEvidenceRequest {
        telos_id: "t-rework-closure".into(),
        condition_id: "verify".into(),
        evidence_ref: "verify/base.json".into(),
        evidence_digest: None,
    })
    .unwrap();

    let synced = cust
        .sync_active_rework_preconditions(SyncActiveReworkPreconditionsRequest {
            telos_id: "t-rework-closure".into(),
            expected_epoch: Some(1),
            preconditions: vec![ConditionInput {
                condition_id: "rework-10-1".into(),
                description: "repair the correctness-blocking review finding".into(),
            }],
        })
        .unwrap();
    assert_eq!(synced.telos.rework_preconditions.len(), 1);
    assert_eq!(synced.telos.revision, 2);

    let judgment = cust
        .judge_goal_closure(ClosureJudgmentRequest {
            telos_id: "t-rework-closure".into(),
            baseline_regressed: false,
        })
        .unwrap();
    assert_eq!(judgment.decision, ClosureDecision::Blocked);
    assert_eq!(judgment.condition_count, 2);
    assert_eq!(judgment.satisfied_condition_count, 1);
    assert_eq!(judgment.unsatisfied_conditions, vec!["rework-10-1"]);
    let snapshot = cust
        .export_observation_snapshot("t-rework-closure")
        .unwrap();
    assert_eq!(snapshot.condition_count, 2);
    assert_eq!(snapshot.satisfied_condition_count, 1);
    assert_eq!(snapshot.unsatisfied_condition_count, 1);

    let refused = cust
        .try_close(TryCloseRequest {
            telos_id: "t-rework-closure".into(),
            baseline_regressed: false,
        })
        .unwrap_err();
    assert!(matches!(refused, TelostateError::UnsatisfiedConditions(_)));

    cust.record_evidence(RecordEvidenceRequest {
        telos_id: "t-rework-closure".into(),
        condition_id: "rework-10-1".into(),
        evidence_ref: "verify/rework-10-1.json".into(),
        evidence_digest: Some("sha256:rework".into()),
    })
    .unwrap();

    let idempotent = cust
        .sync_active_rework_preconditions(SyncActiveReworkPreconditionsRequest {
            telos_id: "t-rework-closure".into(),
            expected_epoch: Some(1),
            preconditions: vec![ConditionInput {
                condition_id: "rework-10-1".into(),
                description: "repair the correctness-blocking review finding".into(),
            }],
        })
        .unwrap();
    assert_eq!(
        idempotent.telos.rework_preconditions[0]
            .evidence_ref
            .as_deref(),
        Some("verify/rework-10-1.json")
    );

    let ready = cust
        .judge_goal_closure(ClosureJudgmentRequest {
            telos_id: "t-rework-closure".into(),
            baseline_regressed: false,
        })
        .unwrap();
    assert_eq!(ready.decision, ClosureDecision::ReadyToClose);
    assert_eq!(ready.satisfied_condition_count, 2);
    assert_eq!(ready.evidence_bound_condition_count, 2);

    let cleared = cust
        .sync_active_rework_preconditions(SyncActiveReworkPreconditionsRequest {
            telos_id: "t-rework-closure".into(),
            expected_epoch: Some(1),
            preconditions: vec![],
        })
        .unwrap();
    assert!(cleared.telos.rework_preconditions.is_empty());
}

#[test]
fn closure_judgment_reports_ready_blocked_and_closed_states() {
    let mut cust = test_custodian();
    create_triad(&mut cust, "t-judgment");
    let judgment_req = |baseline_regressed| ClosureJudgmentRequest {
        telos_id: "t-judgment".into(),
        baseline_regressed,
    };

    let initial = cust.judge_goal_closure(judgment_req(false)).unwrap();
    assert_eq!(initial.decision, ClosureDecision::Blocked);
    assert!(!initial.ready_to_close);
    assert_eq!(initial.unsatisfied_conditions, vec!["verify"]);
    assert_eq!(initial.missing_evidence_conditions, vec!["verify"]);

    cust.record_evidence(RecordEvidenceRequest {
        telos_id: "t-judgment".into(),
        condition_id: "verify".into(),
        evidence_ref: "verify/head.json".into(),
        evidence_digest: Some("sha256:abc".into()),
    })
    .unwrap();
    let ready = cust.judge_goal_closure(judgment_req(false)).unwrap();
    assert_eq!(ready.decision, ClosureDecision::ReadyToClose);
    assert!(ready.ready_to_close);
    assert_eq!(ready.satisfied_condition_count, 1);
    assert_eq!(ready.evidence_bound_condition_count, 1);

    let regressed = cust.judge_goal_closure(judgment_req(true)).unwrap();
    assert_eq!(regressed.decision, ClosureDecision::Blocked);
    assert!(!regressed.ready_to_close);
    assert!(regressed.baseline_regressed);

    cust.try_close(TryCloseRequest {
        telos_id: "t-judgment".into(),
        baseline_regressed: false,
    })
    .unwrap();
    let closed = cust.judge_goal_closure(judgment_req(false)).unwrap();
    assert_eq!(closed.decision, ClosureDecision::Closed);
    assert!(closed.goal_closed);
}

#[test]
fn observation_snapshot_exports_generation_and_closure_metrics() {
    let mut cust = test_custodian();
    create_triad(&mut cust, "t-observe");
    cust.rollback_generation(RollbackGenerationRequest {
        telos_id: "t-observe".into(),
        expected_epoch: Some(1),
        reason: "first attempt polluted".into(),
        clear_condition_evidence: false,
    })
    .unwrap();
    cust.commit_generation(generation_request("t-observe", Some(1)))
        .unwrap();
    cust.record_evidence(RecordEvidenceRequest {
        telos_id: "t-observe".into(),
        condition_id: "verify".into(),
        evidence_ref: "verify/epoch-2.json".into(),
        evidence_digest: None,
    })
    .unwrap();
    cust.try_close(TryCloseRequest {
        telos_id: "t-observe".into(),
        baseline_regressed: false,
    })
    .unwrap();

    let snapshot = cust.export_observation_snapshot("t-observe").unwrap();
    assert!(snapshot.goal_closed);
    assert_eq!(snapshot.current_epoch, 2);
    assert_eq!(snapshot.archived_epochs, vec![1]);
    assert_eq!(snapshot.archived_epoch_count, 1);
    assert_eq!(snapshot.generation_count, 2);
    assert_eq!(snapshot.rewind_count, 0);
    assert_eq!(snapshot.total_rewind_count, 1);
    assert_eq!(snapshot.condition_count, 1);
    assert_eq!(snapshot.satisfied_condition_count, 1);
    assert_eq!(snapshot.evidence_bound_condition_count, 1);
    assert_eq!(snapshot.unsatisfied_condition_count, 0);
    assert_eq!(snapshot.missing_evidence_condition_count, 0);
}

#[test]
fn replacement_generation_cannot_collide_with_retained_rework_namespace() {
    let mut cust = test_custodian();
    create_triad(&mut cust, "t-namespace-collision");
    cust.sync_active_rework_preconditions(SyncActiveReworkPreconditionsRequest {
        telos_id: "t-namespace-collision".into(),
        expected_epoch: Some(1),
        preconditions: vec![ConditionInput {
            condition_id: "repair".into(),
            description: "repair the active correctness finding".into(),
        }],
    })
    .unwrap();
    for condition_id in ["verify", "repair"] {
        cust.record_evidence(RecordEvidenceRequest {
            telos_id: "t-namespace-collision".into(),
            condition_id: condition_id.into(),
            evidence_ref: format!("verify/{condition_id}.json"),
            evidence_digest: Some(format!("sha256:{condition_id}")),
        })
        .unwrap();
    }
    let before = cust.store.get_triad("t-namespace-collision").unwrap();

    let mut invalid = generation_request("t-namespace-collision", Some(1));
    invalid.replace_conditions = Some(vec![ConditionInput {
        condition_id: "repair".into(),
        description: "replacement goal condition".into(),
    }]);
    let err = cust.commit_generation(invalid).unwrap_err();
    assert!(matches!(err, TelostateError::InvalidArgument(_)));
    assert_eq!(
        err.to_string(),
        "invalid_argument: rework precondition collides with goal condition: repair"
    );

    let after = cust.store.get_triad("t-namespace-collision").unwrap();
    assert_eq!(after, before);
    assert_eq!(after.origin.epoch, 1);
    assert!(
        cust.store
            .list_archives("t-namespace-collision")
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        after.telos.conditions[0].evidence_ref.as_deref(),
        Some("verify/verify.json")
    );
    assert_eq!(
        after.telos.rework_preconditions[0].evidence_ref.as_deref(),
        Some("verify/repair.json")
    );
}

#[test]
fn replacement_generation_with_distinct_ids_retains_rework_and_closes_normally() {
    let mut cust = test_custodian();
    create_triad(&mut cust, "t-namespace-distinct");
    cust.sync_active_rework_preconditions(SyncActiveReworkPreconditionsRequest {
        telos_id: "t-namespace-distinct".into(),
        expected_epoch: Some(1),
        preconditions: vec![ConditionInput {
            condition_id: "repair".into(),
            description: "repair the active correctness finding".into(),
        }],
    })
    .unwrap();
    cust.record_evidence(RecordEvidenceRequest {
        telos_id: "t-namespace-distinct".into(),
        condition_id: "repair".into(),
        evidence_ref: "verify/repair.json".into(),
        evidence_digest: None,
    })
    .unwrap();

    let mut commit = generation_request("t-namespace-distinct", Some(1));
    commit.replace_conditions = Some(vec![ConditionInput {
        condition_id: "new-goal".into(),
        description: "replacement goal condition".into(),
    }]);
    let committed = cust.commit_generation(commit).unwrap();
    assert_eq!(committed.origin.epoch, 2);
    assert_eq!(committed.telos.conditions[0].condition_id, "new-goal");
    assert_eq!(
        committed.telos.rework_preconditions[0]
            .evidence_ref
            .as_deref(),
        Some("verify/repair.json")
    );

    cust.record_evidence(RecordEvidenceRequest {
        telos_id: "t-namespace-distinct".into(),
        condition_id: "new-goal".into(),
        evidence_ref: "verify/new-goal.json".into(),
        evidence_digest: None,
    })
    .unwrap();
    let judgment = cust
        .judge_goal_closure(ClosureJudgmentRequest {
            telos_id: "t-namespace-distinct".into(),
            baseline_regressed: false,
        })
        .unwrap();
    assert_eq!(judgment.decision, ClosureDecision::ReadyToClose);
    assert_eq!(judgment.condition_count, 2);
    assert_eq!(judgment.satisfied_condition_count, 2);
    assert_eq!(judgment.evidence_bound_condition_count, 2);

    let closed = cust
        .try_close(TryCloseRequest {
            telos_id: "t-namespace-distinct".into(),
            baseline_regressed: false,
        })
        .unwrap();
    assert_eq!(closed.status, TriadStatus::Closed);
}

#[test]
fn create_rejects_duplicate_or_empty_closure_condition_identifiers() {
    for conditions in [
        vec![
            ConditionInput {
                condition_id: "duplicate".into(),
                description: "first".into(),
            },
            ConditionInput {
                condition_id: "duplicate".into(),
                description: "second".into(),
            },
        ],
        vec![ConditionInput {
            condition_id: "  ".into(),
            description: "blank identifier".into(),
        }],
    ] {
        let mut cust = test_custodian();
        let err = cust
            .create_triad(CreateTriadRequest {
                telos_id: "t-invalid-create".into(),
                origin_summary: "clean baseline".into(),
                baseline_ref: None,
                invariants: vec![],
                objective: "reject an invalid namespace".into(),
                conditions,
                initial_focus: None,
                max_working_slots: None,
            })
            .unwrap_err();
        assert!(matches!(err, TelostateError::InvalidArgument(_)));
        assert!(matches!(
            cust.store.get_triad("t-invalid-create"),
            Err(TelostateError::NotFound(_))
        ));
    }
}

#[test]
fn host_neutral_ports_are_object_safe_and_dependency_free() {
    let mut cust = test_custodian();
    create_triad(&mut cust, "t-port");
    let custody: &mut dyn StateCustodyPort = &mut cust;
    let judgment = custody
        .judge_goal_closure(ClosureJudgmentRequest {
            telos_id: "t-port".into(),
            baseline_regressed: false,
        })
        .unwrap();
    assert_eq!(judgment.decision, ClosureDecision::Blocked);

    let observation: &dyn ObservationSnapshotPort = &cust;
    let snapshot = observation.export_observation_snapshot("t-port").unwrap();
    assert_eq!(snapshot.current_epoch, 1);
    assert!(!snapshot.goal_closed);
}
