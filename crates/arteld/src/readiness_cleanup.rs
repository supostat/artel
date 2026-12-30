use std::sync::Arc;

use artel_agents::Launcher;
use artel_core::environment::ListedEnvironment;
use artel_proto::{CopyProblem, PlannedRuns, ReadinessCancellation};
use artel_worktree::ProjectCopies;

use crate::copies_under_check::CopiesUnderCheck;
use crate::readiness_progress::ReadinessNews;
use crate::readiness_stop::ReadinessStop;

pub struct ReadinessCleanup {
    pub copies: ProjectCopies,
    pub planned: PlannedRuns,
    pub environment: ListedEnvironment,
    pub stop: Arc<ReadinessStop>,
    pub launcher: Launcher,
    pub reason: ReadinessCancellation,
    pub folders_left_alone: Vec<CopyProblem>,
}

impl ReadinessCleanup {
    pub fn run(self, tell: impl Fn(ReadinessNews)) {
        let copies_under_check = CopiesUnderCheck {
            copies: &self.copies,
            planned: &self.planned,
            environment: &self.environment,
            stop: &self.stop,
            launcher: &self.launcher,
            tell: &tell,
        };
        let mut copy_problems = copies_under_check.take_down_what_is_left();
        copy_problems.extend(self.folders_left_alone);
        if self.stop.is_abandoned() {
            return;
        }
        tell(ReadinessNews::Cancelled {
            reason: self.reason,
            copy_problems,
        });
    }
}
