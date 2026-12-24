use std::time::Duration;

use tokio::time::Instant;

use super::opening_failure::OpeningFailure;

pub(crate) struct OpeningClock {
    limit: Duration,
    started_at: Instant,
}

impl OpeningClock {
    pub(crate) fn started(limit: Duration) -> Self {
        Self {
            limit,
            started_at: Instant::now(),
        }
    }

    pub(crate) async fn in_time<Answer>(
        &self,
        stage: &'static str,
        answer: impl Future<Output = Result<Answer, OpeningFailure>>,
    ) -> Result<Answer, OpeningFailure> {
        let time_left = self.limit.saturating_sub(self.started_at.elapsed());
        match tokio::time::timeout(time_left, answer).await {
            Ok(outcome) => outcome,
            Err(_time_is_up) => Err(OpeningFailure {
                stage,
                failure: format!("the session was not open within {:?}", self.limit),
            }),
        }
    }
}
