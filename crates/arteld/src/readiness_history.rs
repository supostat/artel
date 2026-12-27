use artel_proto::{Event, EventKind};

use crate::recorded_readiness_report::RecordedReadinessReport;
use crate::unfinished_readiness_check::UnfinishedReadinessCheck;

#[derive(Default)]
pub struct ReadinessHistory {
    unfinished_check: Option<UnfinishedReadinessCheck>,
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
                self.unfinished_check = Some(UnfinishedReadinessCheck {
                    started_by_event: event.sequence_number,
                    points: None,
                    planned_runs: None,
                });
            }
            EventKind::ReadinessPointsFound(points) => {
                if let Some(check) = &mut self.unfinished_check {
                    check.points = Some(points.clone());
                }
            }
            EventKind::ReadinessRunsPlanned(planned_runs) => {
                if let Some(check) = &mut self.unfinished_check {
                    check.planned_runs = Some(planned_runs.clone());
                }
            }
            EventKind::ReadinessFinished(runs) => {
                if let Some((quick, draft)) = self
                    .unfinished_check
                    .take()
                    .and_then(|check| check.points)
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
            EventKind::ReadinessCancelled { .. } => self.unfinished_check = None,
            _ => {}
        }
    }

    pub fn unfinished_check(&self) -> Option<&UnfinishedReadinessCheck> {
        self.unfinished_check.as_ref()
    }

    pub fn last_report(&self) -> Option<&RecordedReadinessReport> {
        self.last_report.as_ref()
    }
}
