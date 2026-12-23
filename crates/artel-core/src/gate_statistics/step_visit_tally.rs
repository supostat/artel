use super::AgentInRole;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct StepVisitTally {
    pub(super) worked_by: Option<AgentInRole>,
    pub(super) finished_gate_runs: u64,
}
