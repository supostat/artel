use artel_proto::{Event, EventKind, QuickPoints};

use crate::recorded_readiness_report::RecordedReadinessReport;

#[derive(Default)]
pub struct ReadinessHistory {
    has_an_unfinished_check: bool,
    points_of_the_unfinished_check: Option<QuickPoints>,
    last_report: Option<RecordedReadinessReport>,
}

impl ReadinessHistory {
    pub fn of(events: &[Event]) -> Self {
        let mut history = Self::default();
        for event in events {
            history.apply(event);
        }
        history
    }

    pub fn apply(&mut self, event: &Event) {
        match &event.occurrence.kind {
            EventKind::ReadinessStarted => {
                self.has_an_unfinished_check = true;
                self.points_of_the_unfinished_check = None;
            }
            EventKind::ReadinessPointsFound(points) => {
                self.points_of_the_unfinished_check = Some(points.clone());
            }
            EventKind::ReadinessFinished(runs) => {
                self.has_an_unfinished_check = false;
                if let Some((quick, draft)) = self
                    .points_of_the_unfinished_check
                    .take()
                    .zip(event.body.clone())
                {
                    self.last_report = Some(RecordedReadinessReport {
                        finished_at: event.occurrence.time,
                        quick,
                        runs: runs.clone(),
                        draft,
                    });
                }
            }
            EventKind::ReadinessCancelled { .. } => {
                self.has_an_unfinished_check = false;
                self.points_of_the_unfinished_check = None;
            }
            _ => {}
        }
    }

    pub fn has_an_unfinished_check(&self) -> bool {
        self.has_an_unfinished_check
    }

    pub fn last_report(&self) -> Option<&RecordedReadinessReport> {
        self.last_report.as_ref()
    }
}
