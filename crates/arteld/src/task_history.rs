use std::collections::BTreeMap;

use artel_core::task::{FailedCommand, Remark};
use artel_proto::{
    BodyReference, CheckKind, CheckedBranch, ConditionState, ContinuedTask, CopyScript, Event,
    EventKind, GateState, RemovedCopy, ShownCondition, ShownCopy, ShownRefusal, StepProgress,
    TaskStep,
};
use jiff::Timestamp;

use crate::condition_record::ConditionRecord;
use crate::earlier_session::EarlierSession;
use crate::finished_step::FinishedStep;
use crate::recorded_closing::RecordedClosing;
use crate::removal_by_term::RemovalByTerm;
use crate::teardown_end::TeardownEnd;
use crate::unfinished_sync::UnfinishedSync;

const TEARDOWN_HAS_NOT_RUN: &str = "the teardown of the working copy has not run";

#[derive(Debug)]
pub struct TaskHistory {
    task: u64,
    created_by_event: u64,
    workflow: String,
    copy: Option<ShownCopy>,
    removal_by_term: Option<RemovalByTerm>,
    existing_branch: Option<String>,
    continues: Option<ContinuedTask>,
    has_had_a_copy: bool,
    teardown: Option<TeardownEnd>,
    reason_the_copy_is_kept: Option<String>,
    closing: Option<RecordedClosing>,
    remarks_to_work_on: Vec<Remark>,
    branch: Option<String>,
    last_branch_check: Option<CheckedBranch>,
    unfinished_sync: Option<UnfinishedSync>,
    agents_of_roles: BTreeMap<String, String>,
    last_session: Option<EarlierSession>,
    finished_steps: Vec<FinishedStep>,
    last_messages_of_steps: BTreeMap<String, BodyReference>,
    summaries_of_steps: BTreeMap<String, BodyReference>,
    gates_in_the_plan: BTreeMap<String, Vec<String>>,
    gates_of_steps: BTreeMap<String, GateRecord>,
    conditions_of_steps: BTreeMap<String, ConditionRecord>,
    refusals: Vec<ShownRefusal>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassedStep {
    pub step: String,
    pub summary: Option<BodyReference>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GateRecord {
    pub state: GateState,
    pub attempt: Option<u64>,
}

impl TaskHistory {
    pub fn of(task: u64, events: &[Event]) -> Self {
        let mut history = Self {
            task,
            created_by_event: 0,
            workflow: String::new(),
            copy: None,
            removal_by_term: None,
            existing_branch: None,
            continues: None,
            has_had_a_copy: false,
            teardown: None,
            reason_the_copy_is_kept: None,
            closing: None,
            remarks_to_work_on: Vec::new(),
            branch: None,
            last_branch_check: None,
            unfinished_sync: None,
            agents_of_roles: BTreeMap::new(),
            last_session: None,
            finished_steps: Vec::new(),
            last_messages_of_steps: BTreeMap::new(),
            summaries_of_steps: BTreeMap::new(),
            gates_in_the_plan: BTreeMap::new(),
            gates_of_steps: BTreeMap::new(),
            conditions_of_steps: BTreeMap::new(),
            refusals: Vec::new(),
        };
        for event in events {
            history.apply(event);
        }
        history
    }

    pub fn workflow(&self) -> &str {
        &self.workflow
    }

    pub fn copy(&self) -> Option<&ShownCopy> {
        self.copy.as_ref()
    }

    pub fn created_by_event(&self) -> u64 {
        self.created_by_event
    }

    pub fn removal_by_term(&self) -> Option<&RemovalByTerm> {
        self.removal_by_term.as_ref()
    }

    pub fn existing_branch(&self) -> Option<&str> {
        self.existing_branch.as_deref()
    }

    pub fn continues(&self) -> Option<&ContinuedTask> {
        self.continues.as_ref()
    }

    pub fn takeover_not_finished(&self) -> Option<&ContinuedTask> {
        self.continues.as_ref().filter(|_| !self.has_had_a_copy)
    }

    pub fn problem_of_the_teardown(&self) -> Option<String> {
        match self.teardown {
            Some(teardown) => teardown.problem(),
            None => Some(TEARDOWN_HAS_NOT_RUN.to_owned()),
        }
    }

    pub fn reason_the_copy_is_kept(&self) -> Option<&String> {
        self.reason_the_copy_is_kept.as_ref()
    }

    pub fn closing(&self) -> Option<RecordedClosing> {
        self.closing
    }

    pub fn remarks_to_work_on(&self) -> &[Remark] {
        &self.remarks_to_work_on
    }

    pub fn branch(&self) -> Option<&str> {
        self.branch.as_deref()
    }

    pub fn last_branch_check(&self) -> Option<&CheckedBranch> {
        self.last_branch_check.as_ref()
    }

    pub fn unfinished_sync(&self) -> Option<UnfinishedSync> {
        self.unfinished_sync
    }

    pub fn agents_of_roles(&self) -> &BTreeMap<String, String> {
        &self.agents_of_roles
    }

    pub fn last_session(&self) -> Option<&EarlierSession> {
        self.last_session.as_ref()
    }

    pub fn passed_steps(&self) -> impl Iterator<Item = &PassedStep> {
        self.finished_steps.iter().filter_map(FinishedStep::passed)
    }

    pub fn progress_of_finished(&self, step: &str) -> Option<StepProgress> {
        self.finished_steps
            .iter()
            .find(|finished_step| finished_step.id() == step)
            .map(FinishedStep::progress)
    }

    pub fn gate_of(&self, step: &str) -> GateRecord {
        self.gates_of_steps
            .get(step)
            .copied()
            .unwrap_or(GateRecord {
                state: GateState::NotRun,
                attempt: None,
            })
    }

    pub fn condition_of(&self, step: &TaskStep) -> Option<ShownCondition> {
        if step.when.is_empty() {
            return None;
        }
        Some(match self.conditions_of_steps.get(&step.id) {
            Some(condition_record) => condition_record.shown(&step.when),
            None => ShownCondition {
                commands: step.when.clone(),
                state: ConditionState::NotChecked,
            },
        })
    }

    pub fn refusals(&self) -> &[ShownRefusal] {
        &self.refusals
    }

    pub fn apply(&mut self, event: &Event) {
        let occurrence = &event.occurrence;
        if matches!(occurrence.kind, EventKind::DaemonStarted { .. }) {
            self.forget_the_checks_cut_short();
        }
        if occurrence.task != Some(self.task) {
            return;
        }
        match (&occurrence.kind, &occurrence.step) {
            (
                EventKind::TaskCreated {
                    workflow,
                    branch,
                    continues,
                    remarks,
                    steps,
                    ..
                },
                _,
            ) => {
                self.created_by_event = event.sequence_number;
                self.workflow = workflow.clone();
                self.existing_branch.clone_from(branch);
                self.continues.clone_from(continues);
                self.remarks_to_work_on = remarks.iter().map(Remark::from).collect();
                self.branch.clone_from(branch);
                self.gates_in_the_plan = gates_of(steps);
            }
            (EventKind::StepsChanged { steps }, _) => {
                self.take_the_gates_of_the_changed_plan(gates_of(steps));
            }
            (
                EventKind::CopyCreated {
                    directory,
                    branch,
                    base,
                    base_branch,
                },
                _,
            ) => {
                self.copy = Some(ShownCopy {
                    directory: directory.clone(),
                    branch: branch.clone(),
                    base: base.clone(),
                    base_branch: base_branch.clone(),
                });
                self.branch = Some(branch.clone());
                self.has_had_a_copy = true;
            }
            (EventKind::BranchChecked(checked_branch), Some(_)) => {
                self.last_branch_check = Some(checked_branch.clone());
            }
            (
                EventKind::StepChecked {
                    uncommitted: Some(uncommitted),
                    ..
                },
                Some(_),
            ) => {
                if let Some(last_branch_check) = &mut self.last_branch_check {
                    last_branch_check.uncommitted = uncommitted.clone();
                }
            }
            (EventKind::BranchSyncStarted { after_event, .. }, _) => {
                self.unfinished_sync = Some(UnfinishedSync {
                    started_by_event: event.sequence_number,
                    after_event: *after_event,
                });
            }
            (EventKind::BranchSyncFinished(_), _) => self.unfinished_sync = None,
            (
                EventKind::CopyScriptFinished {
                    script: CopyScript::Teardown,
                    exit_code,
                    timed_out,
                },
                _,
            ) => self.teardown = Some(TeardownEnd::recorded_as(*exit_code, *timed_out)),
            (EventKind::CopyKept { reason }, _) => {
                self.reason_the_copy_is_kept = Some(reason.clone());
            }
            (
                EventKind::CopyRemoved {
                    after_days,
                    checkpoint,
                    ..
                },
                _,
            ) => {
                self.copy = None;
                self.reason_the_copy_is_kept = None;
                self.removal_by_term =
                    (after_days.is_some() || checkpoint.is_some()).then(|| RemovalByTerm {
                        event: event.sequence_number,
                        removed_copy: RemovedCopy {
                            removed_at: occurrence.time,
                            after_days: *after_days,
                            checkpoint: checkpoint.clone(),
                        },
                    });
            }
            (EventKind::TaskClosed { .. }, _) => {
                self.closing = Some(RecordedClosing {
                    by_event: event.sequence_number,
                    closed_at: occurrence.time,
                });
                self.forget_the_checks_cut_short();
            }
            (EventKind::SessionOpened { session }, _) => {
                if let (Some(role), Some(agent)) = (&occurrence.role, &occurrence.agent) {
                    self.agents_of_roles.insert(role.clone(), agent.clone());
                }
                self.last_session = occurrence.agent.as_ref().map(|agent| EarlierSession {
                    agent: agent.clone(),
                    session: session.clone(),
                });
            }
            (EventKind::AgentMessage, Some(step)) => {
                if let Some(message) = &event.body {
                    self.last_messages_of_steps
                        .insert(step.clone(), message.clone());
                }
            }
            (EventKind::ToolStepDone, Some(step)) => {
                if let Some(summary) = &event.body {
                    self.summaries_of_steps
                        .insert(step.clone(), summary.clone());
                }
            }
            (EventKind::StepEntered, Some(step)) => {
                if let Some(position) = self
                    .finished_steps
                    .iter()
                    .position(|finished_step| finished_step.id() == step)
                {
                    self.finished_steps.truncate(position);
                }
                self.last_messages_of_steps.remove(step);
                self.summaries_of_steps.remove(step);
                self.forget_the_checks_of_steps_that_wait_again();
            }
            (EventKind::StepPassed, Some(step)) => {
                self.finished_steps.push(FinishedStep::Passed(PassedStep {
                    step: step.clone(),
                    summary: self
                        .summaries_of_steps
                        .get(step)
                        .or_else(|| self.last_messages_of_steps.get(step))
                        .cloned(),
                }));
            }
            (EventKind::StepSkipped { .. }, Some(step)) => {
                self.finished_steps
                    .push(FinishedStep::Skipped { step: step.clone() });
            }
            (EventKind::GateStarted { .. }, Some(step)) => {
                self.record_gate(step, GateState::Running, occurrence.attempt);
            }
            (EventKind::GateFinished { passed }, Some(step)) => {
                let state = if *passed {
                    GateState::Passed
                } else {
                    GateState::Failed
                };
                self.record_gate(step, state, occurrence.attempt);
            }
            (EventKind::GateCancelled, Some(step)) => {
                self.record_gate(step, GateState::Cancelled, occurrence.attempt);
            }
            (
                EventKind::CheckCommandStarted {
                    check: CheckKind::Condition,
                    ..
                },
                Some(step),
            ) => self.record_condition(
                step,
                ConditionRecord::Running {
                    failed_command: None,
                },
            ),
            (
                EventKind::CheckCommandFinished {
                    check: CheckKind::Condition,
                    command,
                    exit_code,
                    timed_out,
                    ..
                },
                Some(step),
            ) if *exit_code != Some(0) => self.record_condition(
                step,
                ConditionRecord::Running {
                    failed_command: Some(FailedCommand {
                        command: command.clone(),
                        exit_code: *exit_code,
                        timed_out: *timed_out,
                        output: event.body.clone(),
                    }),
                },
            ),
            (
                EventKind::CheckFinished {
                    check: CheckKind::Condition,
                    ..
                },
                Some(step),
            ) => self.finish_condition(step),
            (
                EventKind::CheckCancelled {
                    check: CheckKind::Condition,
                },
                Some(step),
            ) => self.record_condition(
                step,
                ConditionRecord::Unknown {
                    broken_command: None,
                },
            ),
            (EventKind::OperatorChannelRefused { operation }, _) => {
                self.count_the_refusal(operation, occurrence.agent.as_ref(), occurrence.time);
            }
            _ => {}
        }
    }

    fn count_the_refusal(&mut self, operation: &str, agent: Option<&String>, moment: Timestamp) {
        let earlier_refusal = self
            .refusals
            .iter_mut()
            .find(|refusal| refusal.operation == operation && refusal.agent.as_ref() == agent);
        match earlier_refusal {
            Some(refusal) => {
                refusal.times += 1;
                refusal.last_at = moment;
            }
            None => self.refusals.push(ShownRefusal {
                operation: operation.to_owned(),
                agent: agent.cloned(),
                times: 1,
                last_at: moment,
            }),
        }
    }

    fn forget_the_checks_of_steps_that_wait_again(&mut self) {
        let is_finished = |step: &str| {
            self.finished_steps
                .iter()
                .any(|finished_step| finished_step.id() == step)
        };
        self.gates_of_steps.retain(|step, _| is_finished(step));
        self.conditions_of_steps.retain(|step, _| is_finished(step));
    }

    fn forget_the_checks_cut_short(&mut self) {
        self.gates_of_steps
            .retain(|_, gate| gate.state != GateState::Running);
        self.conditions_of_steps
            .retain(|_, condition| !matches!(condition, ConditionRecord::Running { .. }));
    }

    fn finish_condition(&mut self, step: &str) {
        if let Some(ConditionRecord::Running { failed_command }) =
            self.conditions_of_steps.get(step).cloned()
        {
            self.record_condition(step, ConditionRecord::finished_after(failed_command));
        }
    }

    fn record_condition(&mut self, step: &str, condition: ConditionRecord) {
        self.conditions_of_steps.insert(step.to_owned(), condition);
    }

    fn take_the_gates_of_the_changed_plan(&mut self, gates: BTreeMap<String, Vec<String>>) {
        let gates_before = std::mem::replace(&mut self.gates_in_the_plan, gates);
        let gates = &self.gates_in_the_plan;
        self.gates_of_steps
            .retain(|step, _| gates.get(step) == gates_before.get(step));
    }

    fn record_gate(&mut self, step: &str, state: GateState, attempt: Option<u64>) {
        self.gates_of_steps
            .insert(step.to_owned(), GateRecord { state, attempt });
    }
}

fn gates_of(steps: &[TaskStep]) -> BTreeMap<String, Vec<String>> {
    steps
        .iter()
        .map(|step| (step.id.clone(), step.gate.clone()))
        .collect()
}
