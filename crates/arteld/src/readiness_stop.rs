use std::sync::{Arc, OnceLock};

use artel_proto::{CheckStage, ReadinessCancellation};

use crate::shell_stop::ShellStop;

#[derive(Default)]
pub struct ReadinessStop {
    reason: OnceLock<ReadinessCancellation>,
    runs: Arc<ShellStop>,
    teardown: Arc<ShellStop>,
}

impl ReadinessStop {
    pub fn cancel(&self, reason: ReadinessCancellation) {
        let _the_first_reason_stays = self.reason.set(reason);
        self.runs.request();
    }

    pub fn abandon(&self) {
        self.teardown.request();
        self.runs.request();
    }

    pub fn cancellation(&self) -> Option<&ReadinessCancellation> {
        self.reason.get()
    }

    pub fn runs_are_stopped(&self) -> bool {
        self.runs.is_requested()
    }

    pub fn is_abandoned(&self) -> bool {
        self.teardown.is_requested()
    }

    pub fn shell_stop_of(&self, stage: CheckStage) -> &Arc<ShellStop> {
        match stage {
            CheckStage::Setup
            | CheckStage::SetupAlone
            | CheckStage::Gate
            | CheckStage::QuickCheck
            | CheckStage::TestCount => &self.runs,
            CheckStage::Teardown => &self.teardown,
        }
    }
}
