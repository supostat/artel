use artel_proto::{CheckedBranch, Occurrence, StepMode, TaskFinish};

use super::super::activity::Activity;
use super::super::branch_check_after_the_gate::BranchCheckAfterTheGate;
use super::super::branch_returns::BranchReturns;
use super::super::standstill::Standstill;
use super::super::step_check::StepCheck;
use super::super::step_phase::StepPhase;
use super::super::sync_after_check::SyncAfterCheck;
use super::super::sync_decision::SyncDecision;
use super::super::test_count::TestCount;
use super::super::{BranchObstacle, HarnessNote, ReadyBranchPurpose, UnreadyBranch};
use super::TaskState;

impl TaskState {
    pub(super) fn branch_the_step_has_to_leave_ready(&self) -> Option<&str> {
        let TaskFinish::Branch = self.finish?;
        self.branch
            .as_deref()
            .filter(|_| self.is_on_the_last_step())
    }

    pub(super) fn needs_the_branch_check(&self) -> bool {
        self.branch_the_step_has_to_leave_ready().is_some()
            || self.shows_the_branch_for_an_approval()
    }

    fn is_checked_once_more_after_a_consent(&self) -> bool {
        self.sync.is_some() && self.branch_the_step_has_to_leave_ready().is_some()
    }

    pub(super) fn runs_the_branch_check(&self) -> bool {
        matches!(self.phase(), Some(StepPhase::BranchCheckRunning { .. }))
    }

    pub(super) fn finish_branch_check(
        &mut self,
        checked_branch: &CheckedBranch,
        occurrence: &Occurrence,
    ) {
        if !self.is_written_on_the_current_step(occurrence) {
            return;
        }
        let Some(StepPhase::BranchCheckRunning { sync }) = self.phase().cloned() else {
            return;
        };
        let phase = if self.holds_unsent_messages() {
            self.standstill_until_the_messages_are_read()
        } else {
            self.phase_after_branch_check(checked_branch, sync)
        };
        self.move_to(phase);
    }

    pub(super) fn phase_after_the_files_are_checked_again(
        &mut self,
        step_check: StepCheck,
        uncommitted: &[String],
    ) -> StepPhase {
        let unready_branch = self
            .branch_the_step_has_to_leave_ready()
            .and_then(|branch| {
                UnreadyBranch::left_with_files(uncommitted, branch, &self.accepted_branch)
            });
        match unready_branch {
            Some(unready_branch) => self.phase_before_the_obstacle(
                BranchObstacle::NotReady(unready_branch),
                Some(step_check),
            ),
            None => {
                self.forget_the_returns_of_the_branch();
                self.phase_after_step_check(step_check)
            }
        }
    }

    pub(super) fn accept_the_branch_as_it_is(&mut self) {
        let Some(StepPhase::AtBranchNotReady {
            obstacle,
            step_check,
        }) = self.phase().cloned()
        else {
            return;
        };
        let main_commit_left_out = match obstacle {
            BranchObstacle::NotReady(unready_branch) => {
                let lag_to_catch_up = unready_branch.lag_to_catch_up.clone();
                self.accepted_branch.accept(unready_branch);
                lag_to_catch_up.map(|lag| lag.main_commit)
            }
            BranchObstacle::NotSynchronized(failed_sync) => Some(failed_sync.main_commit),
        };
        if let Some(main_commit) = main_commit_left_out {
            self.known_test_count
                .forget_the_sync_that_was_refused(&main_commit);
            self.sync_decision = Some(SyncDecision::refusal_of(main_commit));
        }
        self.forget_the_returns_of_the_branch();
        let phase = match step_check.map(|step_check| self.phase_after_step_check(step_check)) {
            Some(StepPhase::Passing(step_check)) => {
                self.phase_after_the_consent_of_the_human(step_check)
            }
            Some(next_question) => next_question,
            None if self.is_checked_once_more_after_a_consent() => StepPhase::BranchCheckRunning {
                sync: SyncAfterCheck::AsDecided,
            },
            None => self.phase_without_a_sync(),
        };
        self.move_to(phase);
    }

    pub(super) fn phase_after_the_consent_of_the_human(
        &mut self,
        step_check: StepCheck,
    ) -> StepPhase {
        if !self.is_checked_once_more_after_a_consent() {
            return StepPhase::Passing(step_check);
        }
        self.compare_from_now_on_with(&step_check);
        self.remarks.clear();
        self.let_the_green_gate_run_once_more();
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.approval_in_force = Some(step_check);
        }
        StepPhase::BranchCheckRunning {
            sync: SyncAfterCheck::AsDecided,
        }
    }

    pub(super) fn reject_the_branch_as_it_is(&mut self) {
        let Some(StepPhase::AtBranchNotReady {
            obstacle,
            step_check,
        }) = self.phase().cloned()
        else {
            return;
        };
        self.forget_the_returns_of_the_branch();
        self.tell_the_agent_about(obstacle, step_check.as_ref());
        self.move_to(StepPhase::Standing {
            cause: Standstill::RetryAsked,
        });
    }

    fn phase_after_branch_check(
        &mut self,
        checked_branch: &CheckedBranch,
        sync: SyncAfterCheck,
    ) -> StepPhase {
        let due_sync = self.sync_that_catches_up_with(checked_branch, sync);
        let lag_to_catch_up = checked_branch.lag.clone().filter(|_| due_sync.is_some());
        let unready_branch = self
            .purpose_of_a_ready_branch(checked_branch, due_sync.is_some())
            .zip(self.branch.as_deref())
            .and_then(|(purpose, branch)| {
                UnreadyBranch::found_by(
                    checked_branch,
                    branch,
                    purpose,
                    &self.accepted_branch,
                    lag_to_catch_up,
                )
            });
        if let Some(unready_branch) = unready_branch {
            return self.phase_before_the_obstacle(BranchObstacle::NotReady(unready_branch), None);
        }
        if let Some(due_sync) = due_sync {
            self.remember_the_chosen_sync(&due_sync, sync);
            return self.phase_before_the_sync(due_sync);
        }
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.branch_returns.forget_those_before_the_gate();
            visit.drop_the_note_about_the_branch();
        }
        if sync == SyncAfterCheck::DoneAlready {
            self.phase_with_a_ready_branch()
        } else {
            self.phase_without_a_sync()
        }
    }

    pub(super) fn phase_without_a_sync(&mut self) -> StepPhase {
        let check_after_the_gate = self
            .visit()
            .and_then(|visit| visit.branch_check_after_the_gate.clone());
        if let Some(BranchCheckAfterTheGate::Running { test_count }) = check_after_the_gate {
            return self.phase_at_the_end_of_the_step(test_count);
        }
        match self
            .visit()
            .and_then(|visit| visit.approval_in_force.clone())
        {
            Some(step_check) => StepPhase::Passing(step_check),
            None => self.phase_with_a_ready_branch(),
        }
    }

    pub(super) fn owes_the_branch_check_after_the_gate(&self) -> bool {
        self.visit().is_some_and(|visit| {
            visit.branch_check_after_the_gate == Some(BranchCheckAfterTheGate::Due)
        })
    }

    pub(super) fn set_the_branch_check_after_the_gate(
        &mut self,
        branch_check: Option<BranchCheckAfterTheGate>,
    ) {
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.branch_check_after_the_gate = branch_check;
        }
    }

    pub(super) fn phase_with_the_end_of_the_step_checked_again(
        &mut self,
        test_count: Option<TestCount>,
    ) -> StepPhase {
        if self.needs_the_branch_check() {
            self.set_the_branch_check_after_the_gate(Some(BranchCheckAfterTheGate::Running {
                test_count,
            }));
            StepPhase::BranchCheckRunning {
                sync: SyncAfterCheck::AsDecided,
            }
        } else {
            self.set_the_branch_check_after_the_gate(None);
            self.phase_at_the_end_of_the_step(test_count)
        }
    }

    pub(super) fn give_up_the_branch_check_after_the_gate(&mut self) {
        let gate_was_green = self.visit().is_some_and(|visit| {
            matches!(
                visit.branch_check_after_the_gate,
                Some(BranchCheckAfterTheGate::Running { .. })
            )
        });
        if gate_was_green {
            self.let_the_green_gate_run_once_more();
        }
        self.set_the_branch_check_after_the_gate(None);
    }

    fn purpose_of_a_ready_branch(
        &self,
        checked_branch: &CheckedBranch,
        sync_is_due: bool,
    ) -> Option<ReadyBranchPurpose> {
        let hides_the_lag_of_the_branch = checked_branch.current_branch.is_none()
            && checked_branch.unfinished_operation.is_some();
        if self.branch_the_step_has_to_leave_ready().is_some() {
            Some(ReadyBranchPurpose::EndOfTheTask)
        } else if sync_is_due || hides_the_lag_of_the_branch {
            Some(ReadyBranchPurpose::SyncWithTheMainBranch)
        } else {
            None
        }
    }

    pub(super) fn phase_with_a_ready_branch(&mut self) -> StepPhase {
        if !self.owes_the_branch_check_after_the_gate() {
            self.give_up_the_branch_check_after_the_gate();
        }
        match self.current_step() {
            Some(step) if !step.gate.is_empty() && !self.checks_the_last_step_before_its_skip() => {
                StepPhase::GateRunning {
                    failed_command: None,
                }
            }
            _ => self.phase_at_the_end_of_the_step(None),
        }
    }

    pub(super) fn phase_before_the_obstacle(
        &mut self,
        obstacle: BranchObstacle,
        step_check: Option<StepCheck>,
    ) -> StepPhase {
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.approval_in_force = None;
        }
        let harness_sends_the_agent_back = self.visit().is_some_and(|visit| {
            visit.mode == StepMode::Auto
                && visit.branch_returns.used_up().is_none()
                && visit.leave.is_none()
        });
        if !harness_sends_the_agent_back {
            return StepPhase::AtBranchNotReady {
                obstacle,
                step_check,
            };
        }
        if let Activity::OnStep(visit) = &mut self.activity {
            match step_check {
                Some(_) => visit.branch_returns.count_one_after_the_gate(),
                None => visit.branch_returns.count_one_before_the_gate(),
            }
        }
        self.tell_the_agent_about(obstacle, step_check.as_ref());
        StepPhase::QUIET
    }

    fn tell_the_agent_about(&mut self, obstacle: BranchObstacle, step_check: Option<&StepCheck>) {
        if step_check.is_some() {
            self.let_the_green_gate_run_once_more();
        }
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.drop_the_note_about_the_branch();
            visit.notes.push(HarnessNote::BranchNotReady { obstacle });
        }
    }

    pub(super) fn forget_the_returns_of_the_branch(&mut self) {
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.branch_returns = BranchReturns::default();
        }
    }
}
