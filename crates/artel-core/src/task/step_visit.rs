use artel_proto::StepMode;

use super::HarnessNote;
use super::branch_returns::BranchReturns;
use super::failed_engagement::FailedEngagement;
use super::provider_outage::ProviderOutage;
use super::step_agent::StepAgent;
use super::step_check::StepCheck;
use super::step_phase::StepPhase;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StepVisit {
    pub(super) step: usize,
    pub(super) mode: StepMode,
    pub(super) attempt: u64,
    pub(super) attempts_allowed: u64,
    pub(super) reminded: bool,
    pub(super) failed_turns_in_a_row: u64,
    pub(super) notes: Vec<HarnessNote>,
    pub(super) phase: StepPhase,
    pub(super) failed_engagement: Option<FailedEngagement>,
    pub(super) agent_of_the_step: Option<StepAgent>,
    pub(super) provider_outage: Option<ProviderOutage>,
    pub(super) branch_returns: BranchReturns,
    pub(super) approval_in_force: Option<StepCheck>,
}

impl StepVisit {
    pub(super) fn drop_the_note_about_the_branch(&mut self) {
        self.notes
            .retain(|note| !matches!(note, HarnessNote::BranchNotReady { .. }));
    }
}
