use artel_proto::TaskOutcome;

use super::Rework;
use super::step_visit::StepVisit;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Activity {
    Entering { step: usize, rework: Option<Rework> },
    OnStep(Box<StepVisit>),
    Closing { outcome: TaskOutcome },
    Closed { outcome: TaskOutcome },
}
