use artel_proto::{EventKind, Occurrence};
use jiff::Timestamp;

use super::super::FailedCommand;
use super::super::activity::Activity;
use super::super::base_gate::BaseGate;
use super::super::copy_state::CopyState;
use super::super::pending_leave::PendingLeave;
use super::super::step_phase::StepPhase;
use super::TaskState;

const EXIT_CODE_OF_AN_UNMET_CONDITION: i32 = 1;

impl TaskState {
    pub(super) fn runs_the_condition(&self) -> bool {
        self.copy == CopyState::Ready
            && self.base_gate == BaseGate::Settled
            && self.has_no_answer_of_the_condition_yet()
    }

    fn has_no_answer_of_the_condition_yet(&self) -> bool {
        matches!(self.phase(), Some(StepPhase::ConditionRunning { .. }))
    }

    fn runs_the_condition_of(&self, occurrence: &Occurrence) -> bool {
        self.is_written_on_the_current_step(occurrence) && self.runs_the_condition()
    }

    pub(super) fn fail_condition_command(
        &mut self,
        failed_command: FailedCommand,
        occurrence: &Occurrence,
    ) {
        if self.runs_the_condition_of(occurrence) {
            self.move_to(StepPhase::ConditionRunning {
                failed_command: Some(failed_command),
            });
        }
    }

    pub(super) fn finish_condition(&mut self, occurrence: &Occurrence) {
        if !self.runs_the_condition_of(occurrence) {
            return;
        }
        let Some(StepPhase::ConditionRunning { failed_command }) = self.phase().cloned() else {
            return;
        };
        match failed_command {
            None => self.move_to(StepPhase::QUIET),
            Some(FailedCommand {
                command,
                exit_code: Some(EXIT_CODE_OF_AN_UNMET_CONDITION),
                ..
            }) => self.skip_the_step_for(command),
            broken_command => self.move_to(StepPhase::AtUnknownCondition { broken_command }),
        }
    }

    fn skip_the_step_for(&mut self, unmet_condition: String) {
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.phase = StepPhase::QUIET;
            visit.leave = Some(PendingLeave::Skip {
                unmet_condition: Some(unmet_condition),
            });
        }
    }

    pub(super) fn cancel_condition(&mut self, occurrence: &Occurrence) {
        if self.runs_the_condition_of(occurrence) {
            self.move_to(StepPhase::AtUnknownCondition {
                broken_command: None,
            });
        }
    }

    pub(super) fn give_up_the_condition_that_has_not_begun(&mut self) {
        if self.has_no_answer_of_the_condition_yet() && !self.runs_the_condition() {
            self.move_to(StepPhase::QUIET);
        }
    }

    pub(super) fn run_the_step_without_the_answer(&mut self) {
        if self.stands_at_an_unknown_condition() {
            self.move_to(StepPhase::QUIET);
        }
    }

    pub(super) fn check_the_condition_again(&mut self) {
        if self.stands_at_an_unknown_condition() {
            self.move_to(StepPhase::ConditionRunning {
                failed_command: None,
            });
        }
    }

    fn stands_at_an_unknown_condition(&self) -> bool {
        matches!(self.phase(), Some(StepPhase::AtUnknownCondition { .. }))
    }

    pub(super) fn occurrence_of_condition(&self, time: Timestamp, kind: EventKind) -> Occurrence {
        if self.runs_the_condition() {
            self.occurrence_on_current_step(time, kind)
        } else {
            self.occurrence(time, kind)
        }
    }
}
