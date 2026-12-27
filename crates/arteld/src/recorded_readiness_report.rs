use artel_proto::{BodyReference, QuickPoints, RunPoints};
use jiff::Timestamp;

#[derive(Debug, Clone)]
pub struct RecordedReadinessReport {
    pub finished_at: Timestamp,
    pub quick: QuickPoints,
    pub runs: RunPoints,
    pub draft: BodyReference,
}
