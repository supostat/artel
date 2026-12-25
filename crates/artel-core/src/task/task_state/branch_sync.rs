use artel_proto::{BodyReference, CheckedBranch, FinishedSync, Occurrence};

use super::super::step_phase::StepPhase;
use super::super::{BranchObstacle, FailedSync};
use super::TaskState;

impl TaskState {
    pub(super) fn shows_the_branch_for_an_approval(&self) -> bool {
        let can_be_behind = self.sync.is_some() && self.main_branch.is_some();
        can_be_behind
            && self
                .current_step()
                .is_some_and(|step| step.approval.is_some())
    }

    pub(super) fn sync_that_catches_up_with(
        &self,
        checked_branch: &CheckedBranch,
    ) -> Option<StepPhase> {
        let method = self.sync?;
        let lag = checked_branch.lag.as_ref()?;
        let has_commits_to_synchronize = !checked_branch.commits.is_empty();
        has_commits_to_synchronize.then(|| StepPhase::BranchSyncRunning {
            method,
            main_commit: lag.main_commit.clone(),
        })
    }

    pub(super) fn runs_the_branch_sync(&self) -> bool {
        matches!(self.phase(), Some(StepPhase::BranchSyncRunning { .. }))
    }

    pub(super) fn finish_branch_sync(
        &mut self,
        finished_sync: &FinishedSync,
        output: Option<&BodyReference>,
        occurrence: &Occurrence,
    ) {
        if !self.is_written_on_the_current_step(occurrence) {
            return;
        }
        let (
            Some(StepPhase::BranchSyncRunning {
                method,
                main_commit,
            }),
            Some(branch_of_the_task),
        ) = (self.phase().cloned(), self.branch.clone())
        else {
            return;
        };
        let phase = match finished_sync {
            FinishedSync::Stopped => StepPhase::BranchCheckRunning {
                follows_a_sync: false,
            },
            _ if self.holds_unsent_messages() => self.standstill_until_the_messages_are_read(),
            FinishedSync::Synchronized { .. } => StepPhase::BranchCheckRunning {
                follows_a_sync: true,
            },
            FinishedSync::Undone {
                conflicting_files,
                timed_out,
            } => self.phase_before_the_obstacle(
                BranchObstacle::NotSynchronized(FailedSync {
                    branch_of_the_task,
                    method,
                    main_commit,
                    conflicting_files: conflicting_files.clone(),
                    timed_out: *timed_out,
                    output: output.cloned(),
                }),
                None,
            ),
        };
        self.move_to(phase);
    }

    pub(super) fn cancel_branch_sync(&mut self, occurrence: &Occurrence) {
        if self.is_written_on_the_current_step(occurrence) && self.runs_the_branch_sync() {
            self.move_to(StepPhase::QUIET);
        }
    }
}
