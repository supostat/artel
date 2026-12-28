use artel_proto::{EventKind, Occurrence, StackMoment};
use jiff::Timestamp;

use super::super::activity::Activity;
use super::super::base_gate::BaseGate;
use super::super::copy_state::CopyState;
use super::super::stack_commands_failure::StackCommandsFailure;
use super::super::step_phase::StepPhase;
use super::super::{FailedCommand, SavedStackState};
use super::TaskState;

impl TaskState {
    pub(super) fn save_the_stack_before_the_work_of_the_step(&mut self) {
        if let Activity::OnStep(visit) = &mut self.activity
            && visit.stack_is_to_be_saved
            && visit.leave.is_none()
            && let StepPhase::Standing { cause } = &visit.phase
        {
            visit.phase = StepPhase::StackSnapshotRunning {
                failed_command: None,
                then: cause.clone(),
            };
        }
    }

    pub(super) fn runs_the_stack_snapshot(&self) -> bool {
        !self.holds_the_step_for_a_restore()
            && self.copy == CopyState::Ready
            && self.base_gate == BaseGate::Settled
            && matches!(self.phase(), Some(StepPhase::StackSnapshotRunning { .. }))
    }

    fn runs_the_stack_snapshot_of(&self, occurrence: &Occurrence) -> bool {
        self.is_written_on_the_current_step(occurrence) && self.runs_the_stack_snapshot()
    }

    fn saves_the_stack_before_the_restore_in(&self, occurrence: &Occurrence) -> bool {
        self.is_written_on_the_current_step(occurrence) && self.saves_the_stack_before_the_restore()
    }

    pub(super) fn fail_stack_snapshot_command(
        &mut self,
        red_command: FailedCommand,
        occurrence: &Occurrence,
    ) {
        if self.saves_the_stack_before_the_restore_in(occurrence) {
            self.fail_to_save_the_stack_before_the_restore(red_command);
            return;
        }
        if !self.runs_the_stack_snapshot_of(occurrence) {
            return;
        }
        if let Activity::OnStep(visit) = &mut self.activity
            && let StepPhase::StackSnapshotRunning { failed_command, .. } = &mut visit.phase
        {
            *failed_command = Some(red_command);
        }
    }

    pub(super) fn finish_stack_snapshot(&mut self, passed: bool, occurrence: &Occurrence) {
        if self.saves_the_stack_before_the_restore_in(occurrence) {
            self.finish_saving_the_stack_before_the_restore(passed);
            return;
        }
        if !self.runs_the_stack_snapshot_of(occurrence) {
            return;
        }
        let Some(StepPhase::StackSnapshotRunning { failed_command, .. }) = self.phase() else {
            return;
        };
        match StackCommandsFailure::of_the_list(passed, failed_command.as_ref()) {
            Some(failure) => self.stand_at_the_failed_stack_snapshot(failure),
            None => self.go_on_from_the_saved_stack(),
        }
    }

    pub(super) fn cancel_stack_snapshot(&mut self, occurrence: &Occurrence) {
        if self.saves_the_stack_before_the_restore_in(occurrence) {
            self.cancel_the_restore();
        } else if self.runs_the_stack_snapshot_of(occurrence) {
            self.stand_at_the_failed_stack_snapshot(StackCommandsFailure::StoppedByTheHuman);
        }
    }

    pub(super) fn give_up_the_stack_snapshot_that_has_not_begun(&mut self) {
        if self.runs_the_stack_snapshot() {
            return;
        }
        if let Activity::OnStep(visit) = &mut self.activity
            && let StepPhase::StackSnapshotRunning { then, .. } = &visit.phase
        {
            visit.phase = StepPhase::Standing {
                cause: then.clone(),
            };
        }
    }

    pub(super) fn save_the_stack_again(&mut self) {
        if let Activity::OnStep(visit) = &mut self.activity
            && let StepPhase::AtFailedStackSnapshot { then, .. } = &visit.phase
        {
            visit.phase = StepPhase::StackSnapshotRunning {
                failed_command: None,
                then: then.clone(),
            };
        }
    }

    pub(super) fn run_the_step_without_a_saved_stack(&mut self) {
        if let Activity::OnStep(visit) = &mut self.activity
            && let StepPhase::AtFailedStackSnapshot { then, .. } = &visit.phase
        {
            visit.stack_is_to_be_saved = false;
            visit.phase = StepPhase::Standing {
                cause: then.clone(),
            };
        }
    }

    pub(super) fn occurrence_of_stack_snapshot(
        &self,
        time: Timestamp,
        kind: EventKind,
    ) -> Occurrence {
        if self.runs_the_stack_snapshot() || self.saves_the_stack_before_the_restore() {
            self.occurrence_on_current_step(time, kind)
        } else {
            self.occurrence(time, kind)
        }
    }

    fn go_on_from_the_saved_stack(&mut self) {
        if let Activity::OnStep(visit) = &mut self.activity
            && let StepPhase::StackSnapshotRunning { then, .. } = &visit.phase
        {
            self.stack_state = Some(SavedStackState {
                number: visit.entered_by_event,
                moment: StackMoment::StartOfStep(self.steps[visit.step].id.clone()),
            });
            visit.stack_is_to_be_saved = false;
            visit.phase = StepPhase::Standing {
                cause: then.clone(),
            };
        }
    }

    fn stand_at_the_failed_stack_snapshot(&mut self, failure: StackCommandsFailure) {
        if let Activity::OnStep(visit) = &mut self.activity
            && let StepPhase::StackSnapshotRunning { then, .. } = &visit.phase
        {
            visit.phase = StepPhase::AtFailedStackSnapshot {
                failure,
                then: then.clone(),
            };
        }
    }
}
