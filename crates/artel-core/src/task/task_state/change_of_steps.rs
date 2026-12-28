use artel_proto::{EventKind, Occurrence, TaskStep};
use jiff::Timestamp;

use super::super::TaskCommandRefusal;
use super::super::activity::Activity;
use super::super::branch_check_after_the_gate::BranchCheckAfterTheGate;
use super::super::changed_field::{
    first_changed_field, first_changed_field_the_current_step_keeps,
};
use super::super::pending_leave::PendingLeave;
use super::super::step_phase::StepPhase;
use super::super::sync_after_check::SyncAfterCheck;
use super::super::test_count_moment::TestCountMoment;
use super::TaskState;
use crate::workflow::StepPlan;

impl TaskState {
    pub fn step_plan(&self) -> StepPlan {
        StepPlan {
            revision: self.steps_set_by_event,
            steps: self.steps.clone(),
        }
    }

    pub(super) fn change_of_steps(
        &self,
        plan: StepPlan,
        time: Timestamp,
    ) -> Result<Option<Occurrence>, TaskCommandRefusal> {
        let StepPlan { revision, steps } = plan;
        let Some(visit) = self.visit() else {
            return Err(TaskCommandRefusal::TaskClosed { task: self.number });
        };
        if revision != self.steps_set_by_event {
            return Err(TaskCommandRefusal::StepPlanIsOutdated { task: self.number });
        }
        let current_step = &self.steps[visit.step];
        for (position, finished_step) in self.steps[..visit.step].iter().enumerate() {
            let same_step = self.step_left_in_its_place(&steps, position)?;
            if let Some(field) = first_changed_field(finished_step, same_step) {
                return Err(TaskCommandRefusal::FinishedStepCannotChange {
                    task: self.number,
                    step: finished_step.id.clone(),
                    field,
                });
            }
        }
        let same_step = self.step_left_in_its_place(&steps, visit.step)?;
        if let Some(field) = first_changed_field_the_current_step_keeps(current_step, same_step) {
            return Err(TaskCommandRefusal::CurrentStepCannotChange {
                task: self.number,
                step: current_step.id.clone(),
                field,
            });
        }
        let is_the_plan_in_force = steps == self.steps;
        Ok((!is_the_plan_in_force)
            .then(|| self.occurrence_on_current_step(time, EventKind::StepsChanged { steps })))
    }

    fn step_left_in_its_place<'steps>(
        &self,
        steps: &'steps [TaskStep],
        position: usize,
    ) -> Result<&'steps TaskStep, TaskCommandRefusal> {
        let step_id = &self.steps[position].id;
        steps
            .get(position)
            .filter(|step| &step.id == step_id)
            .ok_or_else(|| TaskCommandRefusal::StepStaysInItsPlace {
                task: self.number,
                step: step_id.clone(),
            })
    }

    pub(super) fn change_steps(&mut self, steps: &[TaskStep], sequence_number: u64) {
        let Some(current_step_before) = self.current_step().cloned() else {
            return;
        };
        let had_to_leave_the_branch_ready = self.branch_the_step_has_to_leave_ready().is_some();
        self.steps = steps.to_vec();
        self.steps_set_by_event = sequence_number;
        let Some(current_step) = self.current_step().cloned() else {
            return;
        };
        self.move_the_limit_of_attempts(
            current_step_before.max_attempts,
            current_step.max_attempts,
        );
        if self.checks_the_last_step_before_its_skip() {
            self.skip_at_once_unless_still_the_last_step();
            return;
        }
        if current_step.gate != current_step_before.gate {
            self.run_the_changed_gate(&current_step_before.gate, &current_step.gate);
        }
        let has_to_leave_the_branch_ready = self.branch_the_step_has_to_leave_ready().is_some();
        if has_to_leave_the_branch_ready != had_to_leave_the_branch_ready {
            self.check_the_end_of_the_step_again(has_to_leave_the_branch_ready);
        }
        if current_step.quick.is_empty() {
            self.go_on_without_the_quick_check();
        }
    }

    fn move_the_limit_of_attempts(&mut self, max_attempts_before: u32, max_attempts: u32) {
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.attempts_allowed = (visit.attempts_allowed + u64::from(max_attempts))
                .saturating_sub(u64::from(max_attempts_before))
                .max(visit.attempt);
        }
    }

    fn run_the_changed_gate(&mut self, gate_before: &[String], gate: &[String]) {
        let waits_for_the_gate = matches!(self.phase(), Some(StepPhase::GateRunning { .. }));
        if waits_for_the_gate {
            let phase = self.phase_with_a_ready_branch();
            self.move_to(phase);
            return;
        }
        if gate.is_empty() {
            return;
        }
        let stands_after_the_gate = self
            .phase()
            .is_some_and(StepPhase::follows_the_gate_at_once);
        let Activity::OnStep(visit) = &mut self.activity else {
            return;
        };
        let checks_the_branch_after_the_gate = matches!(
            visit.branch_check_after_the_gate,
            Some(BranchCheckAfterTheGate::Running { .. })
        );
        visit.approval_in_force = None;
        if checks_the_branch_after_the_gate {
            visit.branch_check_after_the_gate = None;
        }
        let gate_was_green =
            !gate_before.is_empty() && (stands_after_the_gate || checks_the_branch_after_the_gate);
        if gate_was_green {
            self.let_the_green_gate_run_once_more();
        }
        if stands_after_the_gate {
            let phase = self.phase_with_a_ready_branch();
            self.move_to(phase);
        }
    }

    fn skip_at_once_unless_still_the_last_step(&mut self) {
        let is_still_the_last_step = self.is_on_the_last_step();
        if let Activity::OnStep(visit) = &mut self.activity
            && !is_still_the_last_step
            && !matches!(visit.phase, StepPhase::Passing(_))
            && let Some(PendingLeave::ChecksBeforeTheSkip { unmet_condition }) = visit.leave.clone()
        {
            visit.leave = Some(PendingLeave::Skip { unmet_condition });
        }
    }

    fn check_the_end_of_the_step_again(&mut self, has_to_leave_the_branch_ready: bool) {
        let needs_the_branch_check = self.needs_the_branch_check();
        let Some(visit) = self.visit() else {
            return;
        };
        let has_the_approval = visit.approval_in_force.is_some();
        let phase = match visit.phase.clone() {
            StepPhase::GateRunning { .. }
            | StepPhase::CountingTests {
                moment: TestCountMoment::AfterTheGate,
                ..
            } => {
                self.set_the_branch_check_after_the_gate(
                    has_to_leave_the_branch_ready.then_some(BranchCheckAfterTheGate::Due),
                );
                return;
            }
            StepPhase::StepCheckRunning { test_count } => {
                self.phase_with_the_end_of_the_step_checked_again(test_count)
            }
            StepPhase::AtGateProtection(step_check)
            | StepPhase::AwaitingApproval(step_check)
            | StepPhase::AtBranchNotReady {
                step_check: Some(step_check),
                ..
            } => self.phase_with_the_end_of_the_step_checked_again(step_check.test_count),
            StepPhase::AtBranchNotReady {
                step_check: None, ..
            } if needs_the_branch_check => StepPhase::BranchCheckRunning {
                sync: SyncAfterCheck::AsDecided,
            },
            StepPhase::AtBranchNotReady {
                step_check: None, ..
            } => self.phase_without_a_sync(),
            StepPhase::AtBranchBehind { .. }
            | StepPhase::BranchCheckRunning {
                sync: SyncAfterCheck::AsDecided | SyncAfterCheck::ByTheChosenMethod(_),
            } if !needs_the_branch_check
                || (has_the_approval && !has_to_leave_the_branch_ready) =>
            {
                self.phase_without_a_sync()
            }
            _ => return,
        };
        self.move_to(phase);
    }

    fn go_on_without_the_quick_check(&mut self) {
        let Some(StepPhase::QuickCheckRunning(quick_check)) = self.phase().cloned() else {
            return;
        };
        self.red_commands_of_the_last_quick_check.clear();
        let phase =
            self.phase_after_turn(quick_check.signal_of_the_turn, quick_check.agent_can_signal);
        self.move_to(phase);
    }
}
