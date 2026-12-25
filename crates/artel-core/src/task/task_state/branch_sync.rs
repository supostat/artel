use artel_proto::{BodyReference, CheckedBranch, FinishedSync, Occurrence, SyncMethod};

use super::super::activity::Activity;
use super::super::step_phase::StepPhase;
use super::super::sync_after_check::SyncAfterCheck;
use super::super::sync_decision::SyncDecision;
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
        sync: SyncAfterCheck,
    ) -> Option<StepPhase> {
        let policy = self.sync?;
        let lag = checked_branch.lag.as_ref()?;
        let has_no_commits_to_synchronize = checked_branch.commits.is_empty();
        let stays_where_the_human_left_it = self
            .accepted_branch
            .keeps_the_copy_from_a_sync(checked_branch, self.branch.as_deref()?);
        if has_no_commits_to_synchronize
            || stays_where_the_human_left_it
            || self.refuses_the_sync_with(&lag.main_commit)
        {
            return None;
        }
        let method = match sync {
            SyncAfterCheck::DoneAlready => return None,
            SyncAfterCheck::ByTheChosenMethod(method) => Some(method),
            SyncAfterCheck::AsDecided => self
                .decision_about(&lag.main_commit)
                .and_then(|decision| decision.method)
                .or(policy.method()),
        };
        Some(match method {
            Some(method) => StepPhase::BranchSyncRunning {
                method,
                main_commit: lag.main_commit.clone(),
            },
            None => StepPhase::AtBranchBehind { lag: lag.clone() },
        })
    }

    pub(super) fn decision_about(&self, main_commit: &str) -> Option<&SyncDecision> {
        self.sync_decision
            .as_ref()
            .filter(|decision| decision.main_commit == main_commit)
    }

    pub(super) fn remember_the_chosen_sync(&mut self, due_sync: &StepPhase, sync: SyncAfterCheck) {
        if let (
            StepPhase::BranchSyncRunning { main_commit, .. },
            SyncAfterCheck::ByTheChosenMethod(method),
        ) = (due_sync, sync)
        {
            self.sync_decision = Some(SyncDecision {
                main_commit: main_commit.clone(),
                method: Some(method),
            });
        }
    }

    pub(super) fn synchronize_as_the_human_chose(&mut self, method: SyncMethod) {
        let Some(StepPhase::AtBranchBehind { lag }) = self.phase().cloned() else {
            return;
        };
        self.answer_the_lag(SyncDecision {
            main_commit: lag.main_commit,
            method: Some(method),
        });
    }

    pub(super) fn go_on_without_the_sync(&mut self) {
        let Some(StepPhase::AtBranchBehind { lag }) = self.phase().cloned() else {
            return;
        };
        self.answer_the_lag(SyncDecision::refusal_of(lag.main_commit));
    }

    fn answer_the_lag(&mut self, decision: SyncDecision) {
        let method = decision.method;
        self.sync_decision = Some(decision);
        self.forget_the_returns_of_the_branch();
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.drop_the_note_about_the_branch();
        }
        let phase = match method {
            _ if self.holds_unsent_messages() => self.standstill_until_the_messages_are_read(),
            Some(method) => StepPhase::BranchCheckRunning {
                sync: SyncAfterCheck::ByTheChosenMethod(method),
            },
            None => self.phase_without_a_sync(),
        };
        self.move_to(phase);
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
                sync: SyncAfterCheck::AsDecided,
            },
            _ if self.holds_unsent_messages() => self.standstill_until_the_messages_are_read(),
            FinishedSync::Synchronized { .. } => StepPhase::BranchCheckRunning {
                sync: SyncAfterCheck::DoneAlready,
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
