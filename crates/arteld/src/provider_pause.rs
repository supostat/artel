use std::time::Duration;

use artel_proto::TaskAddress;
use jiff::Timestamp;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;

use crate::work_report::{WorkNews, WorkReport};

pub struct ProviderPause {
    until: Timestamp,
    wait: JoinHandle<()>,
}

impl ProviderPause {
    pub fn begin(
        until: Timestamp,
        task: TaskAddress,
        reports: UnboundedSender<WorkReport>,
    ) -> Self {
        let wait = tokio::spawn(async move {
            tokio::time::sleep(time_left_until(until)).await;
            let _daemon_may_be_stopping = reports.send(WorkReport {
                task,
                news: WorkNews::ProviderPauseWaitedOut { until },
            });
        });
        Self { until, wait }
    }

    pub fn lasts_until(&self, moment: Timestamp) -> bool {
        self.until == moment
    }
}

impl Drop for ProviderPause {
    fn drop(&mut self) {
        self.wait.abort();
    }
}

fn time_left_until(moment: Timestamp) -> Duration {
    Duration::try_from(moment.duration_since(Timestamp::now())).unwrap_or(Duration::ZERO)
}
