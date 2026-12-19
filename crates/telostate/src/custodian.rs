use crate::model::{
    AnchorProjection, ArchivedEpoch, ClosureCondition, DEFAULT_MAX_WORKING_SLOTS, OriginState,
    TelosSpec, TriadRecord, TriadStatus, WorkingState,
};
use crate::store::{Store, insert_epoch_archive, read_triad, upsert_triad};
use crate::{Result, TelostateError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
                .conditions
                .iter_mut()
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
                .conditions
                .iter()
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
        self.store.with_immediate_tx(|tx| {
            let mut rec = load_mutable_triad(tx, &req.telos_id)?;
            rec.working.slots.clear();
            rec.working.blocker = None;
            rec.working.rewind_count += 1;
            rec.working.focus = format!(
                "rewound to epoch {} origin: {}",
                rec.origin.epoch, req.reason
            );
            if req.clear_condition_evidence {
                for c in &mut rec.telos.conditions {
                    c.satisfied = false;
                    c.evidence_ref = None;
                    c.evidence_digest = None;
                }
            }
            rec.status = TriadStatus::Active;
            upsert_triad(tx, &rec)?;
            Ok(rec)
        })
    }

    pub fn advance_epoch(&mut self, req: AdvanceEpochRequest) -> Result<TriadRecord> {
        self.store.with_immediate_tx(|tx| {
            let mut rec = read_triad(tx, &req.telos_id)?
                .ok_or_else(|| TelostateError::NotFound(format!("triad {}", req.telos_id)))?;
            if rec.status == TriadStatus::Abandoned {
                return Err(TelostateError::TerminalState {
                    id: rec.telos_id,
                    status: rec.status.as_str().into(),
                });
            }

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

            let mut next_working =
                WorkingState::new(rec.telos.objective.clone(), rec.working.max_slots);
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
            if let Some(conds) = req.replace_conditions {
                if conds.is_empty() {
                    return Err(TelostateError::InvalidArgument(
                        "replace_conditions must not be empty".into(),
                    ));
                }
                rec.telos.conditions = conds
                    .into_iter()
                    .map(|c| ClosureCondition {
                        condition_id: c.condition_id,
                        description: c.description,
                        satisfied: false,
                        evidence_ref: None,
                        evidence_digest: None,
                    })
                    .collect();
                rec.telos.revision += 1;
            }
            rec.status = TriadStatus::Active;

            upsert_triad(tx, &rec)?;
            Ok(rec)
        })
    }

    pub fn export_anchor(&self, telos_id: &str) -> Result<AnchorProjection> {
        let rec = self.store.get_triad(telos_id)?;
        let unsatisfied_conditions = rec
            .telos
            .conditions
            .iter()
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
