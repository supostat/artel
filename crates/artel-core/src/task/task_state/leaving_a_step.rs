use artel_proto::{EventKind, Occurrence, StepLeave, TaskOutcome};
use jiff::Timestamp;

use super::super::activity::Activity;
use super::super::copy_state::CopyState;
use super::super::pending_leave::PendingLeave;
use super::super::standstill::Standstill;
use super::super::step_phase::StepPhase;
use super::super::step_visit::StepVisit;
use super::super::sync_after_check::SyncAfterCheck;
use super::super::turn_course::TurnCourse;
use super::super::{HarnessNote, Remark, SkippedStep, TaskCommandRefusal};
use super::TaskState;

impl TaskState {
    pub(super) fn request_for_the_leave(
        &self,
        leave: StepLeave,
        time: Timestamp,
    ) -> Result<Occurrence, TaskCommandRefusal> {
        let Some(visit) = self.visit() else {
            return Err(TaskCommandRefusal::TaskClosed { task: self.number });
        };
        if visit.leave.is_some() {
            return Err(TaskCommandRefusal::StepIsBeingLeft {
                task: self.number,
                step: self.steps[visit.step].id.clone(),
            });
        }
        match &leave {
            StepLeave::Skip if self.is_on_the_last_step() => self.refuse_while_messages_wait()?,
            StepLeave::Skip => {}
            StepLeave::Return { to, .. } => self.refuse_unless_reached(to, visit.step)?,
        }
        Ok(self.occurrence_on_current_step(time, EventKind::StepLeaveRequested(leave)))
    }

    fn refuse_unless_reached(
        &self,
        return_step_id: &str,
        current_step: usize,
    ) -> Result<(), TaskCommandRefusal> {
        let reached_steps = &self.steps[..=current_step];
        if reached_steps.iter().any(|step| step.id == return_step_id) {
            Ok(())
        } else {
            Err(TaskCommandRefusal::NoStepToReturnTo {
                task: self.number,
                step: return_step_id.to_owned(),
                reached_steps: reached_steps.iter().map(|step| step.id.clone()).collect(),
            })
        }
    }

    pub(super) fn request_the_leave(&mut self, leave: &StepLeave, occurrence: &Occurrence) {
        if !self.is_written_on_the_current_step(occurrence) {
            return;
        }
        self.give_up_the_condition_that_has_not_begun();
        self.give_up_the_stack_snapshot_that_has_not_begun();
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.leave = Some(PendingLeave::asked_by_the_human(leave));
        }
    }

    pub(super) fn next_move_of_the_leave(&self, time: Timestamp) -> Option<Occurrence> {
        let visit = self.visit()?;
        let leave_of_the_step = match visit.leave.as_ref()? {
            PendingLeave::Skip { .. } | PendingLeave::Return { .. }
                if visit.phase.runs_work_to_stop_before_a_leave() =>
            {
                return self.stop_of_the_work_before_the_leave(visit, time);
            }
            PendingLeave::Return { to, .. } => EventKind::StepReturned { to: to.clone() },
            PendingLeave::Skip { .. } if self.is_on_the_last_step() => return None,
            PendingLeave::ChecksBeforeTheSkip { .. }
                if !matches!(visit.phase, StepPhase::Passing(_)) =>
            {
                return None;
            }
            PendingLeave::Skip { unmet_condition }
            | PendingLeave::ChecksBeforeTheSkip { unmet_condition } => EventKind::StepSkipped {
                unmet_condition: unmet_condition.clone(),
            },
        };
        Some(self.occurrence_on_current_step(time, leave_of_the_step))
    }

    fn stop_of_the_work_before_the_leave(
        &self,
        visit: &StepVisit,
        time: Timestamp,
    ) -> Option<Occurrence> {
        let turn_is_already_stopping = matches!(
            visit.phase,
            StepPhase::TurnRunning {
                course: TurnCourse {
                    stop_requested: true,
                    ..
                },
                ..
            }
        );
        if turn_is_already_stopping {
            None
        } else {
            self.cancellation_of_the_work_of_the_step(time)
        }
    }

    pub(super) fn skip_step(&mut self) {
        let Some(visit) = self.visit().cloned() else {
            return;
        };
        let unmet_condition = match (&visit.leave, &visit.phase) {
            (Some(PendingLeave::Skip { unmet_condition }), _) => unmet_condition.clone(),
            (
                Some(PendingLeave::ChecksBeforeTheSkip { unmet_condition }),
                StepPhase::Passing(accepted),
            ) => {
                self.compare_from_now_on_with(accepted);
                unmet_condition.clone()
            }
            _ => return,
        };
        let mut skipped_steps = visit.skipped_steps_the_agent_has_not_heard_of();
        skipped_steps.push(SkippedStep {
            step: self.steps[visit.step].id.clone(),
            unmet_condition,
        });
        self.questions.clear();
        self.remarks.clear();
        let next_step = visit.step + 1;
        self.activity = if next_step < self.steps.len() {
            let mut opening_notes = vec![HarnessNote::StepsSkipped {
                steps: skipped_steps,
            }];
            opening_notes.extend(visit.words_of_the_interrupted_turn());
            Activity::Entering {
                step: next_step,
                opening_notes,
                checks_the_condition: true,
            }
        } else {
            Activity::Closing {
                outcome: TaskOutcome::Done,
            }
        };
    }

    pub(super) fn return_as_the_human_asked(&mut self) {
        let Some(visit) = self.visit().cloned() else {
            return;
        };
        let Some(PendingLeave::Return { to, remark }) = &visit.leave else {
            return;
        };
        let Some(return_step) = self.steps.iter().position(|step| &step.id == to) else {
            return;
        };
        let mut remarks = visit.remarks_the_agent_has_not_read();
        remarks.append(&mut self.remarks);
        remarks.extend(remark.as_ref().map(|text| Remark {
            text: text.clone(),
            place: None,
        }));
        let opening_notes = self
            .note_about_the_steps_skipped_before(return_step, &visit)
            .into_iter()
            .chain([HarnessNote::ReturnedByTheHuman {
                from: self.steps[visit.step].id.clone(),
                to: to.clone(),
                remarks,
            }])
            .chain(visit.words_of_the_interrupted_turn())
            .collect();
        self.questions.clear();
        self.returns += 1;
        self.activity = Activity::Entering {
            step: return_step,
            opening_notes,
            checks_the_condition: false,
        };
    }

    fn note_about_the_steps_skipped_before(
        &self,
        return_step: usize,
        visit: &StepVisit,
    ) -> Option<HarnessNote> {
        let steps: Vec<SkippedStep> = visit
            .skipped_steps_the_agent_has_not_heard_of()
            .into_iter()
            .filter(|skipped| {
                self.steps[..return_step]
                    .iter()
                    .any(|step| step.id == skipped.step)
            })
            .collect();
        (!steps.is_empty()).then_some(HarnessNote::StepsSkipped { steps })
    }

    pub(super) fn go_on_with_the_skip_of_the_last_step(&mut self) {
        let Some(visit) = self.visit() else {
            return;
        };
        match &visit.leave {
            Some(PendingLeave::Skip { unmet_condition })
                if self.is_on_the_last_step()
                    && self.copy == CopyState::Ready
                    && !visit.phase.runs_work_to_stop_before_a_leave() =>
            {
                if self.holds_unsent_messages() {
                    self.stay_on_the_last_step();
                } else {
                    self.start_the_checks_before_the_skip(unmet_condition.clone());
                }
            }
            Some(PendingLeave::ChecksBeforeTheSkip { .. })
                if matches!(visit.phase, StepPhase::Standing { .. }) =>
            {
                self.stay_on_the_last_step();
            }
            _ => {}
        }
    }

    fn start_the_checks_before_the_skip(&mut self, unmet_condition: Option<String>) {
        self.questions.clear();
        self.leave_the_used_up_attempt_behind();
        self.give_up_the_branch_check_after_the_gate();
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.leave = Some(PendingLeave::ChecksBeforeTheSkip { unmet_condition });
        }
        let phase = if self.branch_the_step_has_to_leave_ready().is_some() {
            StepPhase::BranchCheckRunning {
                sync: SyncAfterCheck::AsDecided,
            }
        } else {
            self.phase_at_the_end_of_the_step(None)
        };
        self.move_to(phase);
    }

    fn leave_the_used_up_attempt_behind(&mut self) {
        let Activity::OnStep(visit) = &mut self.activity else {
            return;
        };
        match visit.phase.clone() {
            StepPhase::AtAttemptCeiling { failed_command } => {
                let failed_attempt = visit.attempt;
                visit.attempts_allowed += 1;
                self.start_next_attempt_after(failed_attempt, failed_command);
            }
            StepPhase::StepCheckRunning { .. }
            | StepPhase::AtGateProtection(_)
            | StepPhase::AwaitingApproval(_)
            | StepPhase::AtReturnCeiling
            | StepPhase::AtBranchNotReady {
                step_check: Some(_),
                ..
            } => self.let_the_green_gate_run_once_more(),
            _ => {}
        }
    }

    fn stay_on_the_last_step(&mut self) {
        let begins_its_work_with_the_messages =
            self.is_skipped_for_an_unmet_condition() && self.holds_unsent_messages();
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.leave = None;
            if visit.phase == StepPhase::QUIET && !begins_its_work_with_the_messages {
                visit.phase = StepPhase::Standing {
                    cause: Standstill::StoppedByTheHuman,
                };
            }
        }
    }

    fn is_skipped_for_an_unmet_condition(&self) -> bool {
        self.visit().is_some_and(|visit| {
            matches!(
                visit.leave,
                Some(
                    PendingLeave::Skip {
                        unmet_condition: Some(_)
                    } | PendingLeave::ChecksBeforeTheSkip {
                        unmet_condition: Some(_)
                    }
                )
            )
        })
    }

    pub(super) fn is_on_the_last_step(&self) -> bool {
        self.visit()
            .is_some_and(|visit| visit.step + 1 == self.steps.len())
    }

    pub(super) fn is_leaving_the_step(&self) -> bool {
        self.visit().is_some_and(|visit| visit.leave.is_some())
    }

    pub(super) fn is_asked_to_leave_the_step_at_once(&self) -> bool {
        self.visit().is_some_and(|visit| {
            matches!(
                visit.leave,
                Some(PendingLeave::Skip { .. } | PendingLeave::Return { .. })
            )
        })
    }

    pub(super) fn checks_the_last_step_before_its_skip(&self) -> bool {
        self.visit().is_some_and(|visit| {
            matches!(visit.leave, Some(PendingLeave::ChecksBeforeTheSkip { .. }))
        })
    }
}
