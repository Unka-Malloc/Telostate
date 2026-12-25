use crate::model::{
    AnchorProjection, ArchivedEpoch, ClosureCondition, ClosureDecision, DEFAULT_MAX_WORKING_SLOTS,
    GoalClosureJudgment, ObservationSnapshot, OriginState, TelosSpec, TriadRecord, TriadStatus,
    WorkingState,
};
use crate::store::{Store, insert_epoch_archive, read_triad, upsert_triad};
use crate::{Result, TelostateError};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConditionInput {
    pub condition_id: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateTriadRequest {
    pub telos_id: String,
    pub origin_summary: String,
    #[serde(default)]
    pub baseline_ref: Option<String>,
    #[serde(default)]
    pub invariants: Vec<String>,
    pub objective: String,
    pub conditions: Vec<ConditionInput>,
    #[serde(default)]
    pub initial_focus: Option<String>,
    #[serde(default)]
    pub max_working_slots: Option<usize>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PatchWorkingRequest {
    pub telos_id: String,
    #[serde(default)]
    pub focus: Option<String>,
    #[serde(default)]
    pub set_blocker: Option<Option<String>>,
    #[serde(default)]
    pub put_slots: BTreeMap<String, String>,
    #[serde(default)]
    pub drop_slots: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordEvidenceRequest {
    pub telos_id: String,
    pub condition_id: String,
    pub evidence_ref: String,
    #[serde(default)]
    pub evidence_digest: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TryCloseRequest {
    pub telos_id: String,
    #[serde(default)]
    pub baseline_regressed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RewindRequest {
    pub telos_id: String,
    pub reason: String,
    #[serde(default)]
    pub clear_condition_evidence: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdvanceEpochRequest {
    pub telos_id: String,
    pub new_origin_summary: String,
    #[serde(default)]
    pub new_baseline_ref: Option<String>,
    #[serde(default)]
    pub new_invariants: Option<Vec<String>>,
    #[serde(default)]
    pub updated_objective: Option<String>,
    #[serde(default)]
    pub replace_conditions: Option<Vec<ConditionInput>>,
    #[serde(default)]
    pub carry_slot_keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommitGenerationRequest {
    pub telos_id: String,
    #[serde(default)]
    pub expected_epoch: Option<u32>,
    pub new_origin_summary: String,
    #[serde(default)]
    pub new_baseline_ref: Option<String>,
    #[serde(default)]
    pub new_invariants: Option<Vec<String>>,
    #[serde(default)]
    pub updated_objective: Option<String>,
    #[serde(default)]
    pub replace_conditions: Option<Vec<ConditionInput>>,
    #[serde(default)]
    pub carry_slot_keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RollbackGenerationRequest {
    pub telos_id: String,
    #[serde(default)]
    pub expected_epoch: Option<u32>,
    pub reason: String,
    #[serde(default)]
    pub clear_condition_evidence: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BeginReworkRequest {
    pub telos_id: String,
    #[serde(default)]
    pub expected_epoch: Option<u32>,
    #[serde(default)]
    pub focus: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncActiveReworkPreconditionsRequest {
    pub telos_id: String,
    #[serde(default)]
    pub expected_epoch: Option<u32>,
    #[serde(default)]
    pub preconditions: Vec<ConditionInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClosureJudgmentRequest {
    pub telos_id: String,
    #[serde(default)]
    pub baseline_regressed: bool,
}

pub struct Custodian {
    pub store: Store,
}

impl Custodian {
    pub fn new(store: Store) -> Self {
        Self { store }
    }

    pub fn create_triad(&mut self, req: CreateTriadRequest) -> Result<TriadRecord> {
        if req.conditions.is_empty() {
            return Err(TelostateError::InvalidArgument(
                "telos requires at least one closure condition".into(),
            ));
        }
        validate_condition_inputs(&req.conditions, "closure condition")?;
        let origin = OriginState {
            epoch: 1,
            summary: req.origin_summary,
            baseline_ref: req.baseline_ref,
            invariants: req.invariants,
        };
        let focus = req.initial_focus.unwrap_or_else(|| req.objective.clone());
        let working = WorkingState::new(
            focus,
            req.max_working_slots.unwrap_or(DEFAULT_MAX_WORKING_SLOTS),
        );
        let conditions = req
            .conditions
            .into_iter()
            .map(|c| ClosureCondition {
                condition_id: c.condition_id,
                description: c.description,
                satisfied: false,
                evidence_ref: None,
                evidence_digest: None,
            })
            .collect();
        let telos = TelosSpec {
            objective: req.objective,
            revision: 1,
            conditions,
            rework_preconditions: Vec::new(),
        };
        let rec = TriadRecord {
            telos_id: req.telos_id.clone(),
            status: TriadStatus::Active,
            origin,
            working,
            telos,
        };

        self.store.with_immediate_tx(|tx| {
            if read_triad(tx, &req.telos_id)?.is_some() {
                return Err(TelostateError::OriginImmutable(req.telos_id));
            }
            upsert_triad(tx, &rec)?;
            Ok(rec)
        })
    }

    pub fn patch_working(&mut self, req: PatchWorkingRequest) -> Result<TriadRecord> {
        self.store.with_immediate_tx(|tx| {
            let mut rec = load_mutable_triad(tx, &req.telos_id)?;
            if let Some(focus) = req.focus {
                rec.working.focus = focus;
            }
            if let Some(blocker_opt) = req.set_blocker {
                rec.working.blocker = blocker_opt;
                rec.status = if rec.working.blocker.is_some() {
                    TriadStatus::Waiting
                } else {
                    TriadStatus::Active
                };
            }
            for k in &req.drop_slots {
                rec.working.slots.remove(k);
            }
            for (k, v) in req.put_slots {
                rec.working.put_slot(k, v);
            }
            upsert_triad(tx, &rec)?;
            Ok(rec)
        })
    }

    pub fn record_evidence(&mut self, req: RecordEvidenceRequest) -> Result<TriadRecord> {
        if req.evidence_ref.trim().is_empty() {
            return Err(TelostateError::EvidenceRequired(req.condition_id));
        }
        self.store.with_immediate_tx(|tx| {
            let mut rec = load_mutable_triad(tx, &req.telos_id)?;
            let cond = rec
                .telos
                .closure_conditions_mut()
                .find(|c| c.condition_id == req.condition_id)
                .ok_or_else(|| {
                    TelostateError::NotFound(format!("condition {}", req.condition_id))
                })?;
            cond.satisfied = true;
            cond.evidence_ref = Some(req.evidence_ref);
            cond.evidence_digest = req.evidence_digest;
            upsert_triad(tx, &rec)?;
            Ok(rec)
        })
    }

    pub fn try_close(&mut self, req: TryCloseRequest) -> Result<TriadRecord> {
        self.store.with_immediate_tx(|tx| {
            let mut rec = load_mutable_triad(tx, &req.telos_id)?;
            if req.baseline_regressed {
                return Err(TelostateError::BaselineRegression(req.telos_id));
            }
            let missing: Vec<String> = rec
                .telos
                .closure_conditions()
                .filter(|c| {
                    !c.satisfied
                        || c.evidence_ref
                            .as_deref()
                            .is_none_or(|s| s.trim().is_empty())
                })
                .map(|c| c.condition_id.clone())
                .collect();
            if !missing.is_empty() {
                return Err(TelostateError::UnsatisfiedConditions(missing));
            }
            rec.working.blocker = None;
            rec.status = TriadStatus::Closed;
            upsert_triad(tx, &rec)?;
            Ok(rec)
        })
    }

    pub fn rewind_to_origin(&mut self, req: RewindRequest) -> Result<TriadRecord> {
        self.store
            .with_immediate_tx(|tx| rewind_in_tx(tx, req, None))
    }

    pub fn rollback_generation(&mut self, req: RollbackGenerationRequest) -> Result<TriadRecord> {
        let expected_epoch = req.expected_epoch;
        let rewind = RewindRequest {
            telos_id: req.telos_id,
            reason: req.reason,
            clear_condition_evidence: req.clear_condition_evidence,
        };
        self.store
            .with_immediate_tx(|tx| rewind_in_tx(tx, rewind, expected_epoch))
    }

    pub fn advance_epoch(&mut self, req: AdvanceEpochRequest) -> Result<TriadRecord> {
        self.store
            .with_immediate_tx(|tx| advance_epoch_in_tx(tx, req, None))
    }

    pub fn commit_generation(&mut self, req: CommitGenerationRequest) -> Result<TriadRecord> {
        let expected_epoch = req.expected_epoch;
        let advance = AdvanceEpochRequest {
            telos_id: req.telos_id,
            new_origin_summary: req.new_origin_summary,
            new_baseline_ref: req.new_baseline_ref,
            new_invariants: req.new_invariants,
            updated_objective: req.updated_objective,
            replace_conditions: req.replace_conditions,
            carry_slot_keys: req.carry_slot_keys,
        };
        self.store
            .with_immediate_tx(|tx| advance_epoch_in_tx(tx, advance, expected_epoch))
    }

    pub fn begin_active_rework(&mut self, req: BeginReworkRequest) -> Result<TriadRecord> {
        self.store.with_immediate_tx(|tx| {
            let mut rec = read_triad(tx, &req.telos_id)?
                .ok_or_else(|| TelostateError::NotFound(format!("triad {}", req.telos_id)))?;
            ensure_expected_epoch(&rec, req.expected_epoch)?;
            if rec.status.is_terminal() {
                return Err(TelostateError::TerminalState {
                    id: rec.telos_id,
                    status: rec.status.as_str().into(),
                });
            }
            if rec.status != TriadStatus::Active {
                return Err(TelostateError::ReworkPreconditionFailed {
                    id: rec.telos_id,
                    status: rec.status.as_str().into(),
                });
            }
            if let Some(focus) = req.focus {
                rec.working.focus = focus;
                upsert_triad(tx, &rec)?;
            }
            Ok(rec)
        })
    }

    pub fn sync_active_rework_preconditions(
        &mut self,
        req: SyncActiveReworkPreconditionsRequest,
    ) -> Result<TriadRecord> {
        self.store.with_immediate_tx(|tx| {
            let mut rec = load_mutable_triad(tx, &req.telos_id)?;
            ensure_expected_epoch(&rec, req.expected_epoch)?;

            validate_condition_inputs(&req.preconditions, "rework precondition")?;

            let mut next = Vec::with_capacity(req.preconditions.len());
            for input in req.preconditions {
                let existing = rec
                    .telos
                    .rework_preconditions
                    .iter()
                    .find(|condition| condition.condition_id == input.condition_id);
                let condition = match existing {
                    Some(condition) if condition.description == input.description => {
                        condition.clone()
                    }
                    _ => ClosureCondition {
                        condition_id: input.condition_id,
                        description: input.description,
                        satisfied: false,
                        evidence_ref: None,
                        evidence_digest: None,
                    },
                };
                next.push(condition);
            }
            validate_condition_namespace(&rec.telos.conditions, &next)?;

            if rec.telos.rework_preconditions != next {
                rec.telos.rework_preconditions = next;
                rec.telos.revision += 1;
                upsert_triad(tx, &rec)?;
            }
            Ok(rec)
        })
    }

    pub fn judge_goal_closure(&self, req: ClosureJudgmentRequest) -> Result<GoalClosureJudgment> {
        let rec = self.store.get_triad(&req.telos_id)?;
        Ok(judge_closure(&rec, req.baseline_regressed))
    }

    pub fn export_observation_snapshot(&self, telos_id: &str) -> Result<ObservationSnapshot> {
        let rec = self.store.get_triad(telos_id)?;
        let archives = self.store.list_archives(telos_id)?;
        let judgment = judge_closure(&rec, false);
        let archived_epochs: Vec<u32> = archives.iter().map(|a| a.epoch).collect();
        let archived_epoch_count = archived_epochs.len();
        let archived_rewinds: u32 = archives
            .iter()
            .map(|archive| archive.final_working.rewind_count)
            .sum();
        Ok(ObservationSnapshot {
            telos_id: rec.telos_id,
            status: rec.status,
            goal_closed: judgment.goal_closed,
            current_epoch: rec.origin.epoch,
            archived_epochs,
            archived_epoch_count: count_u32(archived_epoch_count),
            generation_count: count_u32(archived_epoch_count + 1),
            rewind_count: rec.working.rewind_count,
            total_rewind_count: archived_rewinds.saturating_add(rec.working.rewind_count),
            telos_revision: rec.telos.revision,
            condition_count: judgment.condition_count,
            satisfied_condition_count: judgment.satisfied_condition_count,
            evidence_bound_condition_count: judgment.evidence_bound_condition_count,
            unsatisfied_condition_count: count_u32(judgment.unsatisfied_conditions.len()),
            missing_evidence_condition_count: count_u32(judgment.missing_evidence_conditions.len()),
            working_slot_count: count_u32(rec.working.slots.len()),
            max_working_slots: count_u32(rec.working.max_slots),
            has_blocker: rec.working.blocker.is_some(),
        })
    }

    pub fn export_anchor(&self, telos_id: &str) -> Result<AnchorProjection> {
        let rec = self.store.get_triad(telos_id)?;
        let unsatisfied_conditions = rec
            .telos
            .closure_conditions()
            .filter(|c| !c.satisfied)
            .map(|c| c.condition_id.clone())
            .collect();
        Ok(AnchorProjection {
            anchor_id: rec.telos_id,
            epoch: rec.origin.epoch,
            status: rec.status,
            origin_hint: rec.origin.summary,
            baseline_ref: rec.origin.baseline_ref,
            goal_hint: rec.telos.objective,
            working_summary: rec.working.compact_summary(),
            unsatisfied_conditions,
        })
    }
}

fn rewind_in_tx(
    tx: &rusqlite::Transaction<'_>,
    req: RewindRequest,
    expected_epoch: Option<u32>,
) -> Result<TriadRecord> {
    let mut rec = load_mutable_triad(tx, &req.telos_id)?;
    ensure_expected_epoch(&rec, expected_epoch)?;
    rec.working.slots.clear();
    rec.working.blocker = None;
    rec.working.rewind_count += 1;
    rec.working.focus = format!(
        "rewound to epoch {} origin: {}",
        rec.origin.epoch, req.reason
    );
    if req.clear_condition_evidence {
        for c in rec.telos.closure_conditions_mut() {
            c.satisfied = false;
            c.evidence_ref = None;
            c.evidence_digest = None;
        }
    }
    rec.status = TriadStatus::Active;
    upsert_triad(tx, &rec)?;
    Ok(rec)
}

fn advance_epoch_in_tx(
    tx: &rusqlite::Transaction<'_>,
    req: AdvanceEpochRequest,
    expected_epoch: Option<u32>,
) -> Result<TriadRecord> {
    if req
        .replace_conditions
        .as_ref()
        .is_some_and(|conds| conds.is_empty())
    {
        return Err(TelostateError::InvalidArgument(
            "replace_conditions must not be empty".into(),
        ));
    }
    let mut rec = read_triad(tx, &req.telos_id)?
        .ok_or_else(|| TelostateError::NotFound(format!("triad {}", req.telos_id)))?;
    ensure_expected_epoch(&rec, expected_epoch)?;
    if rec.status == TriadStatus::Abandoned {
        return Err(TelostateError::TerminalState {
            id: rec.telos_id,
            status: rec.status.as_str().into(),
        });
    }

    let replacement_conditions = match req.replace_conditions {
        Some(conditions) => {
            validate_condition_inputs(&conditions, "replacement closure condition")?;
            Some(
                conditions
                    .into_iter()
                    .map(|c| ClosureCondition {
                        condition_id: c.condition_id,
                        description: c.description,
                        satisfied: false,
                        evidence_ref: None,
                        evidence_digest: None,
                    })
                    .collect::<Vec<_>>(),
            )
        }
        None => None,
    };
    let effective_conditions = replacement_conditions
        .as_ref()
        .unwrap_or(&rec.telos.conditions);
    validate_condition_namespace(effective_conditions, &rec.telos.rework_preconditions)?;

    let archive = ArchivedEpoch {
        telos_id: rec.telos_id.clone(),
        epoch: rec.origin.epoch,
        origin: rec.origin.clone(),
        final_working: rec.working.clone(),
        telos_snapshot: rec.telos.clone(),
    };
    insert_epoch_archive(tx, &archive)?;

    let next_epoch = rec.origin.epoch + 1;
    rec.origin = OriginState {
        epoch: next_epoch,
        summary: req.new_origin_summary,
        baseline_ref: req.new_baseline_ref.or(rec.origin.baseline_ref),
        invariants: req.new_invariants.unwrap_or(rec.origin.invariants),
    };

    let mut next_working = WorkingState::new(rec.telos.objective.clone(), rec.working.max_slots);
    for k in &req.carry_slot_keys {
        if let Some(slot) = rec.working.slots.get(k) {
            next_working.put_slot(k.clone(), slot.value.clone());
        }
    }
    rec.working = next_working;

    if let Some(obj) = req.updated_objective {
        rec.telos.objective = obj;
        rec.telos.revision += 1;
        rec.working.focus = rec.telos.objective.clone();
    }
    if let Some(conditions) = replacement_conditions {
        rec.telos.conditions = conditions;
        rec.telos.revision += 1;
    }
    rec.status = TriadStatus::Active;

    upsert_triad(tx, &rec)?;
    Ok(rec)
}

fn validate_condition_inputs(inputs: &[ConditionInput], kind: &str) -> Result<()> {
    let mut seen = BTreeSet::new();
    for input in inputs {
        if input.condition_id.trim().is_empty() || input.description.trim().is_empty() {
            return Err(TelostateError::InvalidArgument(format!(
                "{kind} entries require non-empty condition_id and description"
            )));
        }
        if !seen.insert(input.condition_id.clone()) {
            return Err(TelostateError::InvalidArgument(format!(
                "duplicate {kind}: {}",
                input.condition_id
            )));
        }
    }
    Ok(())
}

fn validate_condition_namespace(
    goal_conditions: &[ClosureCondition],
    rework_preconditions: &[ClosureCondition],
) -> Result<()> {
    validate_stored_condition_ids(goal_conditions, "goal condition")?;
    validate_stored_condition_ids(rework_preconditions, "rework precondition")?;
    for rework in rework_preconditions {
        if goal_conditions
            .iter()
            .any(|goal| goal.condition_id == rework.condition_id)
        {
            return Err(TelostateError::InvalidArgument(format!(
                "rework precondition collides with goal condition: {}",
                rework.condition_id
            )));
        }
    }
    Ok(())
}

fn validate_stored_condition_ids(conditions: &[ClosureCondition], kind: &str) -> Result<()> {
    let mut seen = BTreeSet::new();
    for condition in conditions {
        if condition.condition_id.trim().is_empty() {
            return Err(TelostateError::InvalidArgument(format!(
                "{kind} requires a non-empty condition_id"
            )));
        }
        if !seen.insert(condition.condition_id.clone()) {
            return Err(TelostateError::InvalidArgument(format!(
                "duplicate {kind}: {}",
                condition.condition_id
            )));
        }
    }
    Ok(())
}

fn ensure_expected_epoch(rec: &TriadRecord, expected_epoch: Option<u32>) -> Result<()> {
    if let Some(expected) = expected_epoch
        && rec.origin.epoch != expected
    {
        return Err(TelostateError::GenerationConflict {
            id: rec.telos_id.clone(),
            expected,
            actual: rec.origin.epoch,
        });
    }
    Ok(())
}

fn judge_closure(rec: &TriadRecord, baseline_regressed: bool) -> GoalClosureJudgment {
    let unsatisfied_conditions: Vec<String> = rec
        .telos
        .closure_conditions()
        .filter(|c| !c.satisfied)
        .map(|c| c.condition_id.clone())
        .collect();
    let missing_evidence_conditions: Vec<String> = rec
        .telos
        .closure_conditions()
        .filter(|c| {
            c.evidence_ref
                .as_deref()
                .is_none_or(|evidence| evidence.trim().is_empty())
        })
        .map(|c| c.condition_id.clone())
        .collect();
    let evidence_bound_condition_count = rec
        .telos
        .closure_conditions()
        .filter(|c| {
            c.evidence_ref
                .as_deref()
                .is_some_and(|evidence| !evidence.trim().is_empty())
        })
        .count();
    let satisfied_condition_count = rec
        .telos
        .closure_conditions()
        .filter(|c| c.satisfied)
        .count();
    let goal_closed = rec.status == TriadStatus::Closed;
    let ready_to_close = !rec.status.is_terminal()
        && !baseline_regressed
        && unsatisfied_conditions.is_empty()
        && missing_evidence_conditions.is_empty();
    let decision = if goal_closed {
        ClosureDecision::Closed
    } else if rec.status.is_terminal() {
        ClosureDecision::Terminal
    } else if ready_to_close {
        ClosureDecision::ReadyToClose
    } else {
        ClosureDecision::Blocked
    };
    GoalClosureJudgment {
        telos_id: rec.telos_id.clone(),
        status: rec.status,
        decision,
        goal_closed,
        ready_to_close,
        baseline_regressed,
        condition_count: count_u32(rec.telos.closure_conditions().count()),
        satisfied_condition_count: count_u32(satisfied_condition_count),
        evidence_bound_condition_count: count_u32(evidence_bound_condition_count),
        unsatisfied_conditions,
        missing_evidence_conditions,
    }
}

fn count_u32(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn load_mutable_triad(tx: &rusqlite::Transaction<'_>, telos_id: &str) -> Result<TriadRecord> {
    let rec = read_triad(tx, telos_id)?
        .ok_or_else(|| TelostateError::NotFound(format!("triad {telos_id}")))?;
    if rec.status.is_terminal() {
        return Err(TelostateError::TerminalState {
            id: rec.telos_id,
            status: rec.status.as_str().into(),
        });
    }
    Ok(rec)
}
