use std::sync::Arc;

use artel_proto::ReadinessCancellation;

use crate::readiness_stop::ReadinessStop;

pub struct LedReadinessCheck {
    started_by_event: u64,
    stop: Arc<ReadinessStop>,
}

impl LedReadinessCheck {
    pub fn new(started_by_event: u64, stop: Arc<ReadinessStop>) -> Self {
        Self {
            started_by_event,
            stop,
        }
    }

    pub fn started_by_event(&self) -> u64 {
        self.started_by_event
    }

    pub fn cancel(&self, reason: ReadinessCancellation) {
        self.stop.cancel(reason);
    }

    pub fn abandon(&self) {
        self.stop.abandon();
    }

    pub fn is_ending(&self) -> bool {
        self.stop.cancellation().is_some()
    }
}

impl Drop for LedReadinessCheck {
    fn drop(&mut self) {
        self.abandon();
    }
}
