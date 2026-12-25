pub mod custodian;
pub mod model;
pub mod ports;
pub mod protocol;
pub mod store;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum TelostateError {
    #[error("not_found: {0}")]
    NotFound(String),
    #[error("origin_immutable_in_epoch: use advance_epoch to seal a new S0 ({0})")]
    OriginImmutable(String),
    #[error("terminal_state: triad {id} is already {status}")]
    TerminalState { id: String, status: String },
    #[error("evidence_required: condition {0} cannot be satisfied without evidence_ref")]
    EvidenceRequired(String),
    #[error("baseline_regression: S0 invariants regressed on {0}")]
    BaselineRegression(String),
    #[error("unsatisfied_closure_conditions: {0:?}")]
    UnsatisfiedConditions(Vec<String>),
    #[error("invalid_argument: {0}")]
    InvalidArgument(String),
    #[error("generation_conflict: triad {id} is at epoch {actual}, expected {expected}")]
    GenerationConflict {
        id: String,
        expected: u32,
        actual: u32,
    },
    #[error("rework_precondition_failed: triad {id} is {status}, expected active")]
    ReworkPreconditionFailed { id: String, status: String },
    #[error("storage_error: {0}")]
    Storage(#[from] rusqlite::Error),
    #[error("serialization_error: {0}")]
    Serialization(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, TelostateError>;
