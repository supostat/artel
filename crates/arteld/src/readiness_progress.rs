use artel_proto::{QuickPoints, RunPoints};

pub struct ReadinessProgress {
    pub project: String,
    pub started_by_event: u64,
    pub news: ReadinessNews,
}

pub enum ReadinessNews {
    PointsFound(Box<QuickPoints>),
    Finished { runs: RunPoints, draft: String },
    Failed { failure: String },
}
