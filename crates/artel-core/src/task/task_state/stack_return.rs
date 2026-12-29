use artel_proto::{
    BodyReference, CheckKind, EventKind, Occurrence, ReasonToLeaveTheStack, RestorePoint,
    StackMoment,
};
use jiff::Timestamp;

use super::super::stack_commands_failure::StackCommandsFailure;
use super::super::stack_return::StackReturn;
use super::super::stack_return_stage::StackReturnStage;
use super::super::unreturned_stack::UnreturnedStack;
use super::super::{Effect, FailedCommand, SavedStackState, TaskCommandRefusal};
use super::TaskState;
use crate::attention::{AttentionMatter, DecisionOption, DecisionPoint};

impl TaskState {
    pub fn has_a_stack_state(&self) -> bool {
        self.has_a_stack_state
    }

    pub fn stack_state(&self) -> Option<&SavedStackState> {
        self.stack_state.as_ref()
    }

    pub fn stack_state_at(
        &self,
        point: RestorePoint,
    ) -> Result<&SavedStackState, ReasonToLeaveTheStack> {
        if !self.has_a_stack_state {
            return Err(ReasonToLeaveTheStack::NeverSavedByTheTask);
        }
        self.stack_states_of_points
            .get(&point)
            .ok_or(ReasonToLeaveTheStack::NotSavedForThePoint)
    }

    pub fn returns_the_files_of(&self, restore: u64) -> bool {
        self.stack_return.as_ref().is_some_and(|stack_return| {
            stack_return.number == restore
                && matches!(
                    stack_return.stage,
                    StackReturnStage::ReturningTheFiles { .. }
                )
        })
    }

    pub fn has_kept_the_previous_files_of(&self, restore: u64) -> bool {
        self.stack_return.as_ref().is_some_and(|stack_return| {
            stack_return.number == restore && stack_return.previous_files.is_some()
        })
    }

    pub fn refuse_a_restore(&self) -> Result<(), TaskCommandRefusal> {
        self.refuse_when_closed()?;
        if self.stack_return.is_some() {
            return Err(TaskCommandRefusal::RestoreIsNotOver { task: self.number });
        }
        Ok(())
    }

    pub(super) fn request_for_the_restore(
        &self,
        to: RestorePoint,
        time: Timestamp,
    ) -> Result<Occurrence, TaskCommandRefusal> {
        self.refuse_a_restore()?;
        if self.stack_state_at(to).is_err() {
            return Err(TaskCommandRefusal::StackNotSavedForThePoint { task: self.number });
        }
        Ok(self.occurrence_on_current_step(time, EventKind::RestoreRequested { to }))
    }

    pub fn holds_the_step_for_a_restore(&self) -> bool {
        self.stack_return.is_some() || self.unreturned_stack.is_some()
    }

    pub(super) fn number_of_the_restore(&self) -> Option<u64> {
        self.stack_return
            .as_ref()
            .map(|stack_return| stack_return.number)
    }

    pub(super) fn effects_of_the_restore(&self) -> Vec<Effect> {
        let Some(stack_return) = &self.stack_return else {
            return Vec::new();
        };
        let number = stack_return.number;
        match stack_return.stage {
            StackReturnStage::SavingTheStack { .. } => vec![Effect::SaveStackState { number }],
            StackReturnStage::ReturningTheFiles { .. } => vec![Effect::ReturnFiles {
                number,
                to: stack_return.to,
            }],
            StackReturnStage::ReturningTheStack { .. } => vec![Effect::ReturnStackState {
                number,
                state: stack_return.state.number,
            }],
            StackReturnStage::AtUnsavedStack(_)
            | StackReturnStage::AtUnreturnedFiles { .. }
            | StackReturnStage::BeingCancelled => Vec::new(),
        }
    }

    pub(super) fn next_move_of_the_restore(&self, time: Timestamp) -> Option<Occurrence> {
        let is_being_cancelled = self
            .stack_return
            .as_ref()
            .is_some_and(|stack_return| stack_return.stage == StackReturnStage::BeingCancelled);
        is_being_cancelled
            .then(|| self.occurrence_on_current_step(time, EventKind::RestoreCancelled))
    }

    pub(super) fn cancellation_of_the_restore(&self, time: Timestamp) -> Option<Occurrence> {
        let check = match self.stack_return.as_ref()?.stage {
            StackReturnStage::SavingTheStack { .. } => CheckKind::StackSnapshot,
            StackReturnStage::ReturningTheFiles {
                is_to_stop_after_them: false,
            }
            | StackReturnStage::ReturningTheStack { .. } => CheckKind::StackRestore,
            StackReturnStage::ReturningTheFiles {
                is_to_stop_after_them: true,
            }
            | StackReturnStage::AtUnsavedStack(_)
            | StackReturnStage::AtUnreturnedFiles { .. }
            | StackReturnStage::BeingCancelled => return None,
        };
        Some(self.occurrence_on_current_step(time, EventKind::CheckCancelled { check }))
    }

    pub(super) fn begin_the_restore(&mut self, to: RestorePoint, number: u64) {
        if !self.is_open() || self.stack_return.is_some() {
            return;
        }
        let Ok(state) = self.stack_state_at(to).cloned() else {
            return;
        };
        let stage = if self.unreturned_stack.is_some() {
            StackReturnStage::RETURNING_THE_FILES
        } else {
            StackReturnStage::SAVING_FROM_THE_FIRST_COMMAND
        };
        self.stack_return = Some(StackReturn {
            number,
            to,
            state,
            previous_files: None,
            stage,
        });
    }

    pub(super) fn saves_the_stack_before_the_restore(&self) -> bool {
        self.stack_return.as_ref().is_some_and(|stack_return| {
            matches!(stack_return.stage, StackReturnStage::SavingTheStack { .. })
        })
    }

    pub(super) fn fail_to_save_the_stack_before_the_restore(&mut self, red_command: FailedCommand) {
        if let Some(stack_return) = &mut self.stack_return
            && let StackReturnStage::SavingTheStack { failed_command } = &mut stack_return.stage
        {
            *failed_command = Some(red_command);
        }
    }

    pub(super) fn finish_saving_the_stack_before_the_restore(&mut self, passed: bool) {
        let Some(stack_return) = &mut self.stack_return else {
            return;
        };
        let StackReturnStage::SavingTheStack { failed_command } = &stack_return.stage else {
            return;
        };
        match StackCommandsFailure::of_the_list(passed, failed_command.as_ref()) {
            Some(failure) => stack_return.stage = StackReturnStage::AtUnsavedStack(failure),
            None => {
                let before_the_restore = SavedStackState {
                    number: stack_return.number,
                    moment: StackMoment::BeforeRestore(stack_return.number),
                };
                self.stack_states_of_points.insert(
                    RestorePoint::BeforeRestore(stack_return.number),
                    before_the_restore,
                );
                stack_return.stage = StackReturnStage::RETURNING_THE_FILES;
            }
        }
    }

    pub(super) fn cancel_the_restore(&mut self) {
        self.move_the_restore_to(StackReturnStage::BeingCancelled);
    }

    pub(super) fn end_the_cancelled_restore(&mut self) {
        self.stack_return
            .take_if(|stack_return| stack_return.stage == StackReturnStage::BeingCancelled);
    }

    pub(super) fn keep_the_previous_files_at(&mut self, reference: &str) {
        if let Some(stack_return) = &mut self.stack_return
            && matches!(
                stack_return.stage,
                StackReturnStage::ReturningTheFiles { .. }
            )
        {
            stack_return.previous_files = Some(reference.to_owned());
        }
    }

    pub(super) fn stand_at_the_unreturned_files(&mut self, failure: Option<&BodyReference>) {
        if let Some(stack_return) = &mut self.stack_return
            && matches!(
                stack_return.stage,
                StackReturnStage::ReturningTheFiles { .. }
            )
        {
            stack_return.stage = StackReturnStage::AtUnreturnedFiles {
                failure: failure.cloned(),
            };
        }
    }

    pub(super) fn go_on_from_the_returned_files(&mut self) {
        self.stack_state = None;
        match self
            .stack_return
            .as_ref()
            .map(|stack_return| &stack_return.stage)
        {
            Some(StackReturnStage::ReturningTheFiles {
                is_to_stop_after_them: true,
            }) => self.stand_at_the_unreturned_stack(StackCommandsFailure::StoppedByTheHuman),
            Some(StackReturnStage::ReturningTheFiles {
                is_to_stop_after_them: false,
            }) => self
                .move_the_restore_to(StackReturnStage::RETURNING_THE_STACK_FROM_THE_FIRST_COMMAND),
            _ => self.unreturned_stack = None,
        }
    }

    pub(super) fn fail_stack_restore_command(
        &mut self,
        red_command: FailedCommand,
        occurrence: &Occurrence,
    ) {
        if self.is_written_on_the_current_step(occurrence)
            && let Some(stack_return) = &mut self.stack_return
            && let StackReturnStage::ReturningTheStack { failed_command } = &mut stack_return.stage
        {
            *failed_command = Some(red_command);
        }
    }

    pub(super) fn finish_stack_restore(&mut self, passed: bool, occurrence: &Occurrence) {
        if !self.is_written_on_the_current_step(occurrence) {
            return;
        }
        let Some(stack_return) = &self.stack_return else {
            return;
        };
        let StackReturnStage::ReturningTheStack { failed_command } = &stack_return.stage else {
            return;
        };
        match StackCommandsFailure::of_the_list(passed, failed_command.as_ref()) {
            Some(failure) => self.stand_at_the_unreturned_stack(failure),
            None => {
                self.stack_state = Some(stack_return.state.clone());
                self.stack_return = None;
                self.unreturned_stack = None;
            }
        }
    }

    pub(super) fn cancel_stack_restore(&mut self, occurrence: &Occurrence) {
        if !self.is_written_on_the_current_step(occurrence) {
            return;
        }
        match self
            .stack_return
            .as_ref()
            .map(|stack_return| &stack_return.stage)
        {
            Some(StackReturnStage::ReturningTheFiles { .. }) => {
                self.move_the_restore_to(StackReturnStage::ReturningTheFiles {
                    is_to_stop_after_them: true,
                });
            }
            Some(StackReturnStage::ReturningTheStack { .. }) => {
                self.stand_at_the_unreturned_stack(StackCommandsFailure::StoppedByTheHuman);
            }
            _ => {}
        }
    }

    pub(super) fn occurrence_of_stack_restore(
        &self,
        time: Timestamp,
        kind: EventKind,
    ) -> Occurrence {
        let returns_the_stack = self.stack_return.as_ref().is_some_and(|stack_return| {
            matches!(
                stack_return.stage,
                StackReturnStage::ReturningTheStack { .. }
            )
        });
        if returns_the_stack {
            self.occurrence_on_current_step(time, kind)
        } else {
            self.occurrence(time, kind)
        }
    }

    pub(super) fn repeat_the_held_restore(&mut self) {
        match self
            .stack_return
            .as_ref()
            .map(|stack_return| &stack_return.stage)
        {
            Some(StackReturnStage::AtUnsavedStack(_)) => {
                self.move_the_restore_to(StackReturnStage::SAVING_FROM_THE_FIRST_COMMAND);
            }
            Some(StackReturnStage::AtUnreturnedFiles { .. }) => {
                self.move_the_restore_to(StackReturnStage::RETURNING_THE_FILES);
            }
            _ => {}
        }
    }

    pub(super) fn go_on_without_saving_the_stack(&mut self) {
        self.move_the_restore_to(StackReturnStage::RETURNING_THE_FILES);
    }

    pub(super) fn return_the_stack_again(&mut self) {
        if let Some(UnreturnedStack { stack_return, .. }) = self.unreturned_stack.take() {
            self.stack_return = Some(StackReturn {
                stage: StackReturnStage::RETURNING_THE_STACK_FROM_THE_FIRST_COMMAND,
                ..stack_return
            });
        }
    }

    pub(super) fn leave_the_stack_as_it_is(&mut self) {
        self.unreturned_stack = None;
    }

    pub(super) fn forget_the_restore(&mut self) {
        self.stack_return = None;
        self.unreturned_stack = None;
    }

    pub(super) fn run_the_cut_commands_of_the_restore_again(&mut self) {
        if let Some(stack_return) = &mut self.stack_return
            && let StackReturnStage::SavingTheStack { failed_command }
            | StackReturnStage::ReturningTheStack { failed_command } = &mut stack_return.stage
        {
            *failed_command = None;
        }
    }

    pub(super) fn restore_waits_for_the_human(&self) -> bool {
        self.stack_return
            .as_ref()
            .is_some_and(|stack_return| stack_return.stage.waits_for_the_human())
    }

    pub(super) fn held_restore_offers(&self, option: &str) -> bool {
        self.stack_return
            .as_ref()
            .is_some_and(|stack_return| match stack_return.stage {
                StackReturnStage::AtUnsavedStack(_) => [
                    DecisionOption::RETRY,
                    DecisionOption::CONTINUE,
                    DecisionOption::CANCEL,
                ]
                .contains(&option),
                StackReturnStage::AtUnreturnedFiles { .. } => {
                    [DecisionOption::RETRY, DecisionOption::CANCEL].contains(&option)
                }
                _ => false,
            })
    }

    pub(super) fn matter_of_the_held_restore(&self) -> Option<AttentionMatter> {
        let stack_return = self.stack_return.as_ref()?;
        match &stack_return.stage {
            StackReturnStage::AtUnsavedStack(failure) => Some(AttentionMatter::RestoreHeld {
                decision_point: DecisionPoint::stack_not_saved_before_a_restore(
                    stack_return.to,
                    failure,
                ),
                output: failure.output(),
            }),
            StackReturnStage::AtUnreturnedFiles { failure } => Some(AttentionMatter::RestoreHeld {
                decision_point: DecisionPoint::files_not_returned(
                    stack_return.to,
                    stack_return.previous_files.as_deref(),
                ),
                output: failure.clone(),
            }),
            _ => None,
        }
    }

    pub(super) fn matter_of_the_unreturned_stack(&self) -> Option<AttentionMatter> {
        let UnreturnedStack {
            stack_return,
            failure,
        } = self.unreturned_stack.as_ref()?;
        Some(AttentionMatter::StackRestoreFailed {
            decision_point: DecisionPoint::stack_not_returned(stack_return.to, failure),
            output: failure.output(),
        })
    }

    fn move_the_restore_to(&mut self, stage: StackReturnStage) {
        if let Some(stack_return) = &mut self.stack_return {
            stack_return.stage = stage;
        }
    }

    fn stand_at_the_unreturned_stack(&mut self, failure: StackCommandsFailure) {
        if let Some(stack_return) = self.stack_return.take() {
            self.unreturned_stack = Some(UnreturnedStack {
                stack_return,
                failure,
            });
        }
    }
}
