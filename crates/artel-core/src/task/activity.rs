use artel_proto::{AttentionReason, TaskOutcome};

use super::Rework;
use super::step_phase::StepPhase;
use super::step_visit::StepVisit;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Activity {
    Entering { step: usize, rework: Option<Rework> },
    OnStep(StepVisit),
    Closing { outcome: TaskOutcome },
    Closed { outcome: TaskOutcome },
}

impl Activity {
    pub(super) fn attention_reason(&self) -> Option<AttentionReason> {
        let Self::OnStep(visit) = self else {
            return None;
        };
        match visit.phase {
            StepPhase::AwaitingApproval => Some(AttentionReason::Approval),
            StepPhase::AtAttemptCeiling { .. } => Some(AttentionReason::AttemptCeiling),
            StepPhase::AtReturnCeiling => Some(AttentionReason::ReturnCeiling),
            _ => None,
        }
    }
}
