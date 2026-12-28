use artel_proto::StepMode;

use super::branch_check_after_the_gate::BranchCheckAfterTheGate;
use super::branch_returns::BranchReturns;
use super::failed_engagement::FailedEngagement;
use super::pending_leave::PendingLeave;
use super::provider_outage::ProviderOutage;
use super::step_agent::StepAgent;
use super::step_check::StepCheck;
use super::step_phase::StepPhase;
use super::{HarnessNote, Remark, SkippedStep};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StepVisit {
    pub(super) step: usize,
    pub(super) entered_by_event: u64,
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
    pub(super) branch_check_after_the_gate: Option<BranchCheckAfterTheGate>,
    pub(super) leave: Option<PendingLeave>,
    pub(super) stack_is_to_be_saved: bool,
}

impl StepVisit {
    pub(super) fn drop_the_note_about_the_branch(&mut self) {
        self.notes
            .retain(|note| !matches!(note, HarnessNote::BranchNotReady { .. }));
    }

    pub(super) fn skipped_steps_the_agent_has_not_heard_of(&self) -> Vec<SkippedStep> {
        self.notes
            .iter()
            .filter_map(|note| match note {
                HarnessNote::StepsSkipped { steps } => Some(steps.clone()),
                _ => None,
            })
            .flatten()
            .collect()
    }

    pub(super) fn remarks_the_agent_has_not_read(&self) -> Vec<Remark> {
        self.notes
            .iter()
            .filter_map(|note| match note {
                HarnessNote::Rework { rework, .. } => Some(rework.remarks.clone()),
                HarnessNote::ReturnedByTheHuman { remarks, .. } => Some(remarks.clone()),
                _ => None,
            })
            .flatten()
            .collect()
    }

    pub(super) fn words_of_the_interrupted_turn(&self) -> Option<HarnessNote> {
        self.notes
            .iter()
            .find(|note| matches!(note, HarnessNote::WordsOfTheInterruptedTurn { .. }))
            .cloned()
    }
}
