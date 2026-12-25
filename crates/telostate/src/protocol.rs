use crate::TelostateError;
use crate::custodian::{
    AdvanceEpochRequest, BeginReworkRequest, ClosureJudgmentRequest, CommitGenerationRequest,
    CreateTriadRequest, Custodian, PatchWorkingRequest, RecordEvidenceRequest, RewindRequest,
    RollbackGenerationRequest, SyncActiveReworkPreconditionsRequest, TryCloseRequest,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const PROTOCOL: &str = "telostate.runtime.v1";

#[derive(Debug, Deserialize)]
pub struct RequestEnvelope {
    pub protocol: String,
    pub id: u64,
    pub op: String,
    #[serde(default)]
    pub payload: Value,
}

#[derive(Debug, Serialize)]
pub struct ResponseEnvelope {
    pub protocol: &'static str,
    pub id: u64,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorBody>,
}

#[derive(Debug, Serialize)]
pub struct ErrorBody {
    pub code: String,
    pub reason: String,
}

#[derive(Deserialize)]
struct TelosIdArgs {
    telos_id: String,
}

pub fn handle_line(cust: &mut Custodian, line: &str) -> ResponseEnvelope {
    let parsed: std::result::Result<RequestEnvelope, _> = serde_json::from_str(line);
    let req = match parsed {
        Ok(r) => r,
        Err(e) => return err_env(0, "invalid_request", e.to_string()),
    };
    if req.protocol != PROTOCOL {
        return err_env(
            req.id,
            "protocol_mismatch",
            format!("expected {PROTOCOL}, got {}", req.protocol),
        );
    }
    match dispatch_op(cust, &req.op, req.payload) {
        Ok(val) => ResponseEnvelope {
            protocol: PROTOCOL,
            id: req.id,
            ok: true,
            result: Some(val),
            error: None,
        },
        Err(err) => {
            let (code, reason) = map_err(&err);
            err_env(req.id, code, reason)
        }
    }
}

fn dispatch_op(cust: &mut Custodian, op: &str, payload: Value) -> crate::Result<Value> {
    match op {
        "describe" => Ok(json!({
            "protocol": PROTOCOL,
            "engine": "telostate",
            "version": env!("CARGO_PKG_VERSION"),
            "operations": [
                "describe",
                "create_triad",
                "get_triad",
                "patch_working",
                "record_evidence",
                "try_close",
                "rewind_to_origin",
                "advance_epoch",
                "commit_generation",
                "rollback_generation",
                "begin_active_rework",
                "sync_active_rework_preconditions",
                "judge_goal_closure",
                "export_observation_snapshot",
                "export_anchor",
                "list_archives",
            ],
        })),
        "create_triad" => {
            let req: CreateTriadRequest = serde_json::from_value(payload)?;
            Ok(serde_json::to_value(cust.create_triad(req)?)?)
        }
        "get_triad" => {
            let args: TelosIdArgs = serde_json::from_value(payload)?;
            Ok(serde_json::to_value(cust.store.get_triad(&args.telos_id)?)?)
        }
        "patch_working" => {
            let req: PatchWorkingRequest = serde_json::from_value(payload)?;
            Ok(serde_json::to_value(cust.patch_working(req)?)?)
        }
        "record_evidence" => {
            let req: RecordEvidenceRequest = serde_json::from_value(payload)?;
            Ok(serde_json::to_value(cust.record_evidence(req)?)?)
        }
        "try_close" => {
            let req: TryCloseRequest = serde_json::from_value(payload)?;
            Ok(serde_json::to_value(cust.try_close(req)?)?)
        }
        "rewind_to_origin" => {
            let req: RewindRequest = serde_json::from_value(payload)?;
            Ok(serde_json::to_value(cust.rewind_to_origin(req)?)?)
        }
        "advance_epoch" => {
            let req: AdvanceEpochRequest = serde_json::from_value(payload)?;
            Ok(serde_json::to_value(cust.advance_epoch(req)?)?)
        }
        "commit_generation" => {
            let req: CommitGenerationRequest = serde_json::from_value(payload)?;
            Ok(serde_json::to_value(cust.commit_generation(req)?)?)
        }
        "rollback_generation" => {
            let req: RollbackGenerationRequest = serde_json::from_value(payload)?;
            Ok(serde_json::to_value(cust.rollback_generation(req)?)?)
        }
        "begin_active_rework" => {
            let req: BeginReworkRequest = serde_json::from_value(payload)?;
            Ok(serde_json::to_value(cust.begin_active_rework(req)?)?)
        }
        "sync_active_rework_preconditions" => {
            let req: SyncActiveReworkPreconditionsRequest = serde_json::from_value(payload)?;
            Ok(serde_json::to_value(
                cust.sync_active_rework_preconditions(req)?,
            )?)
        }
        "judge_goal_closure" => {
            let req: ClosureJudgmentRequest = serde_json::from_value(payload)?;
            Ok(serde_json::to_value(cust.judge_goal_closure(req)?)?)
        }
        "export_observation_snapshot" => {
            let args: TelosIdArgs = serde_json::from_value(payload)?;
            Ok(serde_json::to_value(
                cust.export_observation_snapshot(&args.telos_id)?,
            )?)
        }
        "export_anchor" => {
            let args: TelosIdArgs = serde_json::from_value(payload)?;
            Ok(serde_json::to_value(cust.export_anchor(&args.telos_id)?)?)
        }
        "list_archives" => {
            let args: TelosIdArgs = serde_json::from_value(payload)?;
            Ok(serde_json::to_value(
                cust.store.list_archives(&args.telos_id)?,
            )?)
        }
        other => Err(TelostateError::InvalidArgument(format!(
            "unsupported_operation: {other}"
        ))),
    }
}

fn map_err(err: &TelostateError) -> (&'static str, String) {
    match err {
        TelostateError::NotFound(_) => ("not_found", err.to_string()),
        TelostateError::OriginImmutable(_) => ("origin_immutable", err.to_string()),
        TelostateError::TerminalState { .. } => ("terminal_state", err.to_string()),
        TelostateError::EvidenceRequired(_) => ("evidence_required", err.to_string()),
        TelostateError::BaselineRegression(_) => ("baseline_regression", err.to_string()),
        TelostateError::UnsatisfiedConditions(_) => ("unsatisfied_conditions", err.to_string()),
        TelostateError::InvalidArgument(m) if m.starts_with("unsupported_operation:") => {
            ("unsupported_operation", m.clone())
        }
        TelostateError::InvalidArgument(_) => ("invalid_argument", err.to_string()),
        TelostateError::GenerationConflict { .. } => ("generation_conflict", err.to_string()),
        TelostateError::ReworkPreconditionFailed { .. } => {
            ("rework_precondition_failed", err.to_string())
        }
        TelostateError::Storage(_) => ("storage_error", err.to_string()),
        TelostateError::Serialization(_) => ("invalid_payload", err.to_string()),
    }
}

fn err_env(id: u64, code: &str, reason: String) -> ResponseEnvelope {
    ResponseEnvelope {
        protocol: PROTOCOL,
        id,
        ok: false,
        result: None,
        error: Some(ErrorBody {
            code: code.into(),
            reason,
        }),
    }
}
