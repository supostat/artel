use super::step_phase::StepPhase;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StepVisit {
    pub(super) step: usize,
    pub(super) attempt: u64,
    pub(super) attempts_allowed: u64,
    pub(super) phase: StepPhase,
}
