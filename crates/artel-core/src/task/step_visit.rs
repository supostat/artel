use artel_proto::StepMode;

use super::HarnessNote;
use super::failed_engagement::FailedEngagement;
use super::step_phase::StepPhase;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StepVisit {
    pub(super) step: usize,
    pub(super) mode: StepMode,
    pub(super) attempt: u64,
    pub(super) attempts_allowed: u64,
    pub(super) reminded: bool,
    pub(super) notes: Vec<HarnessNote>,
    pub(super) phase: StepPhase,
    pub(super) failed_engagement: Option<FailedEngagement>,
}
