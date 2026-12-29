use artel_proto::{EventKind, Occurrence};
use jiff::Timestamp;

use super::super::activity::Activity;
use super::super::pending_leave::PendingLeave;
use super::super::step_phase::StepPhase;
use super::super::{Effect, StartOfWork, TaskCommandRefusal};
use super::TaskState;

impl TaskState {
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn holds_back(&self, effect: &Effect, start_of_work: StartOfWork) -> bool {
        if let Some(ordering_event) = self.event_that_ordered(effect) {
            return start_of_work.waits_for_an_answer_about_the_event(ordering_event);
        }
        let begins_no_work = matches!(
            effect,
            Effect::CancelTurn { .. } | Effect::WaitForTheProvider { .. }
        );
        self.new_work_waits(start_of_work) && !begins_no_work
    }

    pub fn holds_back_what_an_unverified_line_began(&self, start_of_work: StartOfWork) -> bool {
        self.pending_effects()
            .iter()
            .filter_map(|effect| self.event_that_ordered(effect))
            .any(|event| start_of_work.waits_for_an_answer_about_the_event(event))
    }

    fn event_that_ordered(&self, unfinished: &Effect) -> Option<u64> {
        match (unfinished, &self.activity) {
            (Effect::FoldCopy, Activity::Closed { by_event, .. }) => Some(*by_event),
            (
                Effect::SaveStackState { .. }
                | Effect::ReturnFiles { .. }
                | Effect::ReturnStackState { .. },
                _,
            ) => self.number_of_the_restore(),
            _ => None,
        }
    }

    pub(super) fn new_work_waits(&self, start_of_work: StartOfWork) -> bool {
        self.paused || start_of_work != StartOfWork::Allowed
    }

    pub(super) fn closing_waits(&self, start_of_work: StartOfWork) -> bool {
        self.paused
            || matches!(
                start_of_work,
                StartOfWork::WaitsForAnAnswerAboutTheJournal { .. }
            )
    }

    pub fn skips_its_last_step_after_the_pause(&self) -> bool {
        self.paused
            && self.is_on_the_last_step()
            && self.visit().is_some_and(|visit| match &visit.leave {
                Some(PendingLeave::Skip { .. }) => true,
                Some(PendingLeave::ChecksBeforeTheSkip { .. }) => {
                    visit.phase.awaited_subject().is_none()
                }
                Some(PendingLeave::Return { .. }) | None => false,
            })
    }

    pub(super) fn request_for_the_pause(
        &self,
        time: Timestamp,
    ) -> Result<Occurrence, TaskCommandRefusal> {
        self.refuse_when_closed()?;
        if self.paused {
            return Err(TaskCommandRefusal::TaskIsPausedAlready { task: self.number });
        }
        Ok(self.occurrence_on_current_step(time, EventKind::TaskPaused))
    }

    pub(super) fn request_for_the_end_of_the_pause(
        &self,
        time: Timestamp,
    ) -> Result<Occurrence, TaskCommandRefusal> {
        self.refuse_when_closed()?;
        if !self.paused {
            return Err(TaskCommandRefusal::TaskIsNotPaused { task: self.number });
        }
        Ok(self.occurrence_on_current_step(time, EventKind::TaskResumed))
    }

    pub(super) fn pause(&mut self) {
        if self.is_open() {
            self.paused = true;
        }
    }

    pub(super) fn resume(&mut self) {
        self.paused = false;
        self.read_the_messages_that_came_while_the_closing_waited();
    }

    pub(super) fn read_the_messages_that_came_while_the_closing_waited(&mut self) {
        let message_came_after_the_end_of_the_step =
            matches!(self.phase(), Some(StepPhase::Passing(_))) && self.holds_unsent_messages();
        if message_came_after_the_end_of_the_step {
            self.set_the_end_of_the_step_aside();
        }
    }

    pub(super) fn is_kept_from_passing_its_last_step(&self, start_of_work: StartOfWork) -> bool {
        self.closing_waits(start_of_work)
            && self.is_on_the_last_step()
            && !self.is_asked_to_leave_the_step_at_once()
            && matches!(self.phase(), Some(StepPhase::Passing(_)))
    }
}
