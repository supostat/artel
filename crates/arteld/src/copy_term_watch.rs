use std::collections::BTreeSet;
use std::time::Duration;

use artel_proto::TaskAddress;
use jiff::Timestamp;
use tokio::time::Instant;

use crate::time_left::time_left_until;

const LONGEST_REST_BETWEEN_ROUNDS: Duration = Duration::from_secs(60 * 60);

#[derive(Default)]
pub struct CopyTermWatch {
    next_round: Option<Instant>,
    taken_up_in_this_round: BTreeSet<TaskAddress>,
}

impl CopyTermWatch {
    pub fn next_round(&self) -> Option<Instant> {
        self.next_round
    }

    pub fn begin_a_round(&mut self) {
        self.next_round = None;
        self.taken_up_in_this_round.clear();
    }

    pub fn take_up(&mut self, task: TaskAddress) {
        self.taken_up_in_this_round.insert(task);
    }

    pub fn has_taken_up(&self, task: &TaskAddress) -> bool {
        self.taken_up_in_this_round.contains(task)
    }

    pub fn rest_until(&mut self, nearest_date: Option<Timestamp>) {
        let rest = nearest_date
            .map(time_left_until)
            .map_or(LONGEST_REST_BETWEEN_ROUNDS, |time_left| {
                time_left.min(LONGEST_REST_BETWEEN_ROUNDS)
            });
        self.next_round = Some(Instant::now() + rest);
    }
}
