use artel_proto::TaskOutcome;

use super::HarnessNote;
use super::step_visit::StepVisit;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Activity {
    Entering {
        step: usize,
        opening_notes: Vec<HarnessNote>,
        checks_the_condition: bool,
    },
    OnStep(Box<StepVisit>),
    Closing {
        outcome: TaskOutcome,
    },
    Closed {
        outcome: TaskOutcome,
        by_event: u64,
    },
}
