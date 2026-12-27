use artel_proto::{PlannedRuns, QuickPoints};

pub struct UnfinishedReadinessCheck {
    pub started_by_event: u64,
    pub points: Option<QuickPoints>,
    pub planned_runs: Option<PlannedRuns>,
}
