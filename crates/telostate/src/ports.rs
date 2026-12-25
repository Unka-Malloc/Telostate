use crate::Result;
use crate::custodian::{
    BeginReworkRequest, ClosureJudgmentRequest, CommitGenerationRequest, Custodian,
    RollbackGenerationRequest, SyncActiveReworkPreconditionsRequest,
};
use crate::model::{GoalClosureJudgment, ObservationSnapshot, TriadRecord};

/// Host-neutral custody port for the `<S0, St, S*>` state triad.
///
/// The port deliberately uses only Telostate-owned request and model types. A
/// host runtime can adapt its own workflow vocabulary to these operations
/// without Telostate depending on host-specific types or crates.
pub trait StateCustodyPort {
    fn commit_generation(&mut self, req: CommitGenerationRequest) -> Result<TriadRecord>;
    fn rollback_generation(&mut self, req: RollbackGenerationRequest) -> Result<TriadRecord>;
    fn begin_active_rework(&mut self, req: BeginReworkRequest) -> Result<TriadRecord>;
    fn sync_active_rework_preconditions(
        &mut self,
        req: SyncActiveReworkPreconditionsRequest,
    ) -> Result<TriadRecord>;
    fn judge_goal_closure(&self, req: ClosureJudgmentRequest) -> Result<GoalClosureJudgment>;
}

/// Read-only observation port consumed by external probes.
///
/// Implementations expose measurements only; probes cannot mutate state through
/// this surface. The types are plain serde data and introduce no probe-specific
/// crate dependency.
pub trait ObservationSnapshotPort {
    fn export_observation_snapshot(&self, telos_id: &str) -> Result<ObservationSnapshot>;
}

impl StateCustodyPort for Custodian {
    fn commit_generation(&mut self, req: CommitGenerationRequest) -> Result<TriadRecord> {
        Custodian::commit_generation(self, req)
    }

    fn rollback_generation(&mut self, req: RollbackGenerationRequest) -> Result<TriadRecord> {
        Custodian::rollback_generation(self, req)
    }

    fn begin_active_rework(&mut self, req: BeginReworkRequest) -> Result<TriadRecord> {
        Custodian::begin_active_rework(self, req)
    }

    fn sync_active_rework_preconditions(
        &mut self,
        req: SyncActiveReworkPreconditionsRequest,
    ) -> Result<TriadRecord> {
        Custodian::sync_active_rework_preconditions(self, req)
    }

    fn judge_goal_closure(&self, req: ClosureJudgmentRequest) -> Result<GoalClosureJudgment> {
        Custodian::judge_goal_closure(self, req)
    }
}

impl ObservationSnapshotPort for Custodian {
    fn export_observation_snapshot(&self, telos_id: &str) -> Result<ObservationSnapshot> {
        Custodian::export_observation_snapshot(self, telos_id)
    }
}
