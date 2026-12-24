use std::time::Duration;

use tokio::time::Instant;

use super::SessionLimits;
use super::expired_limit::ExpiredLimit;

pub(crate) struct TurnClock {
    limits: SessionLimits,
    time_left_for_the_turn: Duration,
    counting_since: Option<Instant>,
    silent_since: Instant,
    cancelled_at: Option<Instant>,
}

impl TurnClock {
    pub(crate) fn started(limits: SessionLimits) -> Self {
        let now = Instant::now();
        Self {
            limits,
            time_left_for_the_turn: limits.turn,
            counting_since: Some(now),
            silent_since: now,
            cancelled_at: None,
        }
    }

    pub(crate) fn hear_the_agent(&mut self) {
        self.silent_since = Instant::now();
    }

    pub(crate) fn stand_while_the_human_decides(&mut self) {
        if let Some(counting_since) = self.counting_since.take() {
            self.time_left_for_the_turn = self
                .time_left_for_the_turn
                .saturating_sub(counting_since.elapsed());
        }
    }

    pub(crate) fn go_on_after_the_human(&mut self) {
        if self.counting_since.is_none() {
            let now = Instant::now();
            self.counting_since = Some(now);
            self.silent_since = now;
        }
    }

    pub(crate) fn count_the_answer_to_the_cancel(&mut self) {
        self.cancelled_at.get_or_insert_with(Instant::now);
    }

    pub(crate) async fn next_expired_limit(&self) -> ExpiredLimit {
        match self.next_expiry() {
            Some((moment, limit)) => {
                tokio::time::sleep_until(moment).await;
                limit
            }
            None => std::future::pending().await,
        }
    }

    fn next_expiry(&self) -> Option<(Instant, ExpiredLimit)> {
        if let Some(cancelled_at) = self.cancelled_at {
            return cancelled_at
                .checked_add(self.limits.answer_to_cancel)
                .map(|moment| (moment, ExpiredLimit::AnswerToCancel));
        }
        let end_of_the_turn = self
            .counting_since?
            .checked_add(self.time_left_for_the_turn)
            .map(|moment| (moment, ExpiredLimit::Turn));
        let end_of_the_silence = self
            .silent_since
            .checked_add(self.limits.silence)
            .map(|moment| (moment, ExpiredLimit::Silence));
        end_of_the_turn
            .into_iter()
            .chain(end_of_the_silence)
            .min_by_key(|(moment, _)| *moment)
    }
}
