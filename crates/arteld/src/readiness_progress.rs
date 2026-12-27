use artel_proto::{
    CheckStage, CheckedCopy, CopyProblem, PlannedRuns, QuickPoints, ReadinessCancellation,
    RunPoints,
};
use jiff::Timestamp;

use crate::finished_command::FinishedCommand;

pub struct ReadinessProgress {
    pub project: String,
    pub started_by_event: u64,
    pub news: ReadinessNews,
}

pub enum ReadinessNews {
    PointsFound(Box<QuickPoints>),
    RunsPlanned(PlannedRuns),
    StageStarted {
        copy: CheckedCopy,
        stage: CheckStage,
    },
    CommandStarted {
        command: String,
        pid: u32,
        started_at: Option<Timestamp>,
    },
    CommandFinished(FinishedCommand),
    Finished {
        runs: Box<RunPoints>,
        draft: String,
    },
    Cancelled {
        reason: ReadinessCancellation,
        copy_problems: Vec<CopyProblem>,
    },
}

impl ReadinessNews {
    pub fn ends_the_check(&self) -> bool {
        matches!(self, Self::Finished { .. } | Self::Cancelled { .. })
    }
}
