use std::collections::BTreeMap;

use artel_core::task::Remark;
use artel_proto::{
    BodyReference, CheckedBranch, ContinuedTask, Event, EventKind, GateState, ShownCopy,
};

use crate::earlier_session::EarlierSession;

#[derive(Debug)]
pub struct TaskHistory {
    task: u64,
    workflow: String,
    copy: Option<ShownCopy>,
    existing_branch: Option<String>,
    continues: Option<ContinuedTask>,
    has_had_a_copy: bool,
    remarks_to_work_on: Vec<Remark>,
    branch: Option<String>,
    last_branch_check: Option<CheckedBranch>,
    unfinished_sync: Option<u64>,
    agents_of_roles: BTreeMap<String, String>,
    last_session: Option<EarlierSession>,
    passed_steps: Vec<PassedStep>,
    last_messages_of_steps: BTreeMap<String, BodyReference>,
    summaries_of_steps: BTreeMap<String, BodyReference>,
    gates_of_steps: BTreeMap<String, GateRecord>,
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
            workflow: String::new(),
            copy: None,
            existing_branch: None,
            continues: None,
            has_had_a_copy: false,
            remarks_to_work_on: Vec::new(),
            branch: None,
            last_branch_check: None,
            unfinished_sync: None,
            agents_of_roles: BTreeMap::new(),
            last_session: None,
            passed_steps: Vec::new(),
            last_messages_of_steps: BTreeMap::new(),
            summaries_of_steps: BTreeMap::new(),
            gates_of_steps: BTreeMap::new(),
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

    pub fn existing_branch(&self) -> Option<&str> {
        self.existing_branch.as_deref()
    }

    pub fn continues(&self) -> Option<&ContinuedTask> {
        self.continues.as_ref()
    }

    pub fn takeover_not_finished(&self) -> Option<&ContinuedTask> {
        self.continues.as_ref().filter(|_| !self.has_had_a_copy)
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

    pub fn unfinished_sync(&self) -> Option<u64> {
        self.unfinished_sync
    }

    pub fn agents_of_roles(&self) -> &BTreeMap<String, String> {
        &self.agents_of_roles
    }

    pub fn last_session(&self) -> Option<&EarlierSession> {
        self.last_session.as_ref()
    }

    pub fn passed_steps(&self) -> &[PassedStep] {
        &self.passed_steps
    }

    pub fn has_passed(&self, step: &str) -> bool {
        self.passed_steps
            .iter()
            .any(|passed_step| passed_step.step == step)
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

    pub fn apply(&mut self, event: &Event) {
        let occurrence = &event.occurrence;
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
                    ..
                },
                _,
            ) => {
                self.workflow = workflow.clone();
                self.existing_branch.clone_from(branch);
                self.continues.clone_from(continues);
                self.remarks_to_work_on = remarks.iter().map(Remark::from).collect();
                self.branch.clone_from(branch);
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
                self.unfinished_sync = Some(*after_event);
            }
            (EventKind::BranchSyncFinished(_), _) => self.unfinished_sync = None,
            (EventKind::CopyRemoved { .. }, _) => self.copy = None,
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
                    .passed_steps
                    .iter()
                    .position(|passed_step| &passed_step.step == step)
                {
                    self.passed_steps.truncate(position);
                }
                self.last_messages_of_steps.remove(step);
                self.summaries_of_steps.remove(step);
                self.gates_of_steps.remove(step);
            }
            (EventKind::StepPassed, Some(step)) => self.passed_steps.push(PassedStep {
                step: step.clone(),
                summary: self
                    .summaries_of_steps
                    .get(step)
                    .or_else(|| self.last_messages_of_steps.get(step))
                    .cloned(),
            }),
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
            _ => {}
        }
    }

    fn record_gate(&mut self, step: &str, state: GateState, attempt: Option<u64>) {
        self.gates_of_steps
            .insert(step.to_owned(), GateRecord { state, attempt });
    }
}
