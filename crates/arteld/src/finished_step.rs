use artel_proto::StepProgress;

use crate::task_history::PassedStep;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FinishedStep {
    Passed(PassedStep),
    Skipped { step: String },
}

impl FinishedStep {
    pub fn id(&self) -> &str {
        match self {
            Self::Passed(passed_step) => &passed_step.step,
            Self::Skipped { step } => step,
        }
    }

    pub fn progress(&self) -> StepProgress {
        match self {
            Self::Passed(_) => StepProgress::Passed,
            Self::Skipped { .. } => StepProgress::Skipped,
        }
    }

    pub fn passed(&self) -> Option<&PassedStep> {
        match self {
            Self::Passed(passed_step) => Some(passed_step),
            Self::Skipped { .. } => None,
        }
    }
}
