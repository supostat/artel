use std::collections::BTreeMap;

use artel_proto::{
    AttentionReason, BodyReference, CeilingChoice, CopyScript, Event, EventKind, Occurrence,
    SignalSource, StepMode, TaskOutcome, TaskStep,
};
use jiff::Timestamp;

use super::activity::Activity;
use super::copy_state::CopyState;
use super::session::Session;
use super::step_phase::StepPhase;
use super::step_visit::StepVisit;
use super::{
    Effect, FailedGateCommand, OpenAttention, ReadySignal, Remark, RemarkPlace, Rework,
    TaskCommand, TaskCommandRefusal, TurnPrompt,
};
use crate::workflow::{Step, WorkflowTemplate};

const SEQUENCE_NUMBER_BEFORE_THE_JOURNAL_ASSIGNS_ONE: u64 = 0;

#[derive(Debug, Clone, PartialEq)]
pub struct TaskState {
    number: u64,
    title: String,
    steps: Vec<TaskStep>,
    copy: CopyState,
    session: Option<Session>,
    last_turn: u64,
    activity: Activity,
    open_attention: Option<OpenAttention>,
    remarks: Vec<Remark>,
    returns_by_rejecting_step: BTreeMap<String, u64>,
    extra_returns_by_rejecting_step: BTreeMap<String, u64>,
    passed_steps: u64,
    returns: u64,
    agent_milliseconds: u64,
    human_wait_milliseconds: u64,
}

impl TaskState {
    pub fn creation(
        number: u64,
        title: &str,
        template: &WorkflowTemplate,
        time: Timestamp,
    ) -> Vec<Occurrence> {
        let steps: Vec<TaskStep> = template.steps().iter().map(Step::task_step).collect();
        let state = Self::new(number, title.to_owned(), steps.clone());
        let created = state.occurrence(
            time,
            EventKind::TaskCreated {
                title: title.to_owned(),
                workflow: template.name().to_owned(),
                steps,
            },
        );
        let mut occurrences = vec![created];
        occurrences.extend(state.consequences(time));
        occurrences
    }

    pub fn fold<'events>(
        number: u64,
        events: impl IntoIterator<Item = &'events Event>,
    ) -> Option<Self> {
        let mut folded: Option<Self> = None;
        for event in events {
            match &mut folded {
                Some(state) => state.apply(event),
                None => folded = Self::created_by(number, event),
            }
        }
        folded
    }

    pub fn apply(&mut self, event: &Event) {
        self.apply_recorded(
            event.sequence_number,
            event.body.as_ref(),
            &event.occurrence,
        );
    }

    pub fn decide(
        &self,
        command: TaskCommand,
        time: Timestamp,
    ) -> Result<Vec<Occurrence>, TaskCommandRefusal> {
        let first_occurrence = self.first_occurrence_of(command, time)?;
        let mut state = self.clone();
        state.apply_not_recorded_yet(&first_occurrence);
        let mut occurrences = vec![first_occurrence];
        occurrences.extend(state.consequences(time));
        Ok(occurrences)
    }

    pub fn consequences(&self, time: Timestamp) -> Vec<Occurrence> {
        let mut state = self.clone();
        let mut consequences = Vec::new();
        while let Some(consequence) = state.next_consequence(time) {
            let state_before = state.clone();
            state.apply_not_recorded_yet(&consequence);
            let moved_the_task = state != state_before;
            if !moved_the_task {
                break;
            }
            consequences.push(consequence);
        }
        consequences
    }

    pub fn pending_effects(&self) -> Vec<Effect> {
        match (&self.activity, self.copy) {
            (Activity::Closed { .. }, CopyState::Ready | CopyState::SetupFailed) => {
                vec![Effect::FoldCopy]
            }
            (Activity::Entering { .. } | Activity::OnStep(_), CopyState::Unprepared) => {
                vec![Effect::PrepareCopy]
            }
            (Activity::OnStep(visit), CopyState::Ready) => self.effects_of_visit(visit),
            _ => Vec::new(),
        }
    }

    pub fn number(&self) -> u64 {
        self.number
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn steps(&self) -> &[TaskStep] {
        &self.steps
    }

    pub fn current_step(&self) -> Option<&TaskStep> {
        self.visit().map(|visit| &self.steps[visit.step])
    }

    pub fn attempt(&self) -> Option<u64> {
        self.visit().map(|visit| visit.attempt)
    }

    pub fn last_turn(&self) -> u64 {
        self.last_turn
    }

    pub fn open_attention(&self) -> Option<&OpenAttention> {
        self.open_attention.as_ref()
    }

    pub fn remarks(&self) -> &[Remark] {
        &self.remarks
    }

    pub fn outcome(&self) -> Option<TaskOutcome> {
        match self.activity {
            Activity::Closed { outcome } => Some(outcome),
            _ => None,
        }
    }

    fn new(number: u64, title: String, steps: Vec<TaskStep>) -> Self {
        let activity = if steps.is_empty() {
            Activity::Closing {
                outcome: TaskOutcome::Done,
            }
        } else {
            Activity::Entering {
                step: 0,
                rework: None,
            }
        };
        Self {
            number,
            title,
            steps,
            copy: CopyState::Unprepared,
            session: None,
            last_turn: 0,
            activity,
            open_attention: None,
            remarks: Vec::new(),
            returns_by_rejecting_step: BTreeMap::new(),
            extra_returns_by_rejecting_step: BTreeMap::new(),
            passed_steps: 0,
            returns: 0,
            agent_milliseconds: 0,
            human_wait_milliseconds: 0,
        }
    }

    fn created_by(number: u64, event: &Event) -> Option<Self> {
        if event.occurrence.task != Some(number) {
            return None;
        }
        match &event.occurrence.kind {
            EventKind::TaskCreated { title, steps, .. } => {
                Some(Self::new(number, title.clone(), steps.clone()))
            }
            _ => None,
        }
    }

    fn apply_not_recorded_yet(&mut self, occurrence: &Occurrence) {
        self.apply_recorded(
            SEQUENCE_NUMBER_BEFORE_THE_JOURNAL_ASSIGNS_ONE,
            None,
            occurrence,
        );
    }

    fn apply_recorded(
        &mut self,
        sequence_number: u64,
        body: Option<&BodyReference>,
        occurrence: &Occurrence,
    ) {
        if occurrence.kind == EventKind::DaemonStarted {
            self.lose_the_processes_of_the_previous_daemon();
            return;
        }
        if occurrence.task != Some(self.number) {
            return;
        }
        match &occurrence.kind {
            EventKind::StepEntered => self.enter_step(occurrence),
            EventKind::StepPassed => self.pass_step(),
            EventKind::StepReturned { to } => self.return_to_step(to),
            EventKind::TaskClosed { .. } => self.close(),
            EventKind::CopyScriptFinished { script, exit_code } => {
                self.finish_copy_script(*script, *exit_code);
            }
            EventKind::SessionOpened { .. } => self.open_session(occurrence),
            EventKind::TurnStarted => self.start_turn(occurrence),
            EventKind::TurnEnded { .. } => self.end_turn(occurrence),
            EventKind::TurnInterrupted => self.interrupt_turn(occurrence),
            EventKind::ReadySignalled { source } => self.accept_ready_signal(*source, occurrence),
            EventKind::GateCommandFinished { command, exit_code } => {
                self.finish_gate_command(command, *exit_code, body, occurrence);
            }
            EventKind::GateFinished { passed } => self.finish_gate(*passed, occurrence),
            EventKind::RemarkAdded { text, file, line } => self.add_remark(text, file, *line),
            EventKind::StepApproved => self.approve_step(),
            EventKind::StepRejected => self.reject_step(),
            EventKind::AttentionRaised { reason } => {
                self.raise_attention(*reason, sequence_number, occurrence.time);
            }
            EventKind::AttentionResolved { raised, choice } => {
                self.resolve_attention(*raised, *choice, occurrence.time);
            }
            EventKind::DaemonStarted
            | EventKind::JournalRepaired { .. }
            | EventKind::TaskCreated { .. }
            | EventKind::AgentMessage
            | EventKind::Unrecognized => {}
        }
    }

    fn lose_the_processes_of_the_previous_daemon(&mut self) {
        self.session = None;
        if let Some(StepPhase::TurnRunning {
            turn,
            ready_signalled,
            ..
        }) = self.phase().cloned()
        {
            self.move_to(StepPhase::TurnOrphaned {
                turn,
                ready_signalled,
            });
        }
    }

    fn enter_step(&mut self, occurrence: &Occurrence) {
        let Activity::Entering { step, rework } = &self.activity else {
            return;
        };
        let entered_step = &self.steps[*step];
        if occurrence.step.as_deref() != Some(entered_step.id.as_str()) {
            return;
        }
        let phase = match (rework, entered_step.mode) {
            (Some(rework), _) => StepPhase::TurnDue {
                prompt: TurnPrompt::Rework {
                    task_title: self.title.clone(),
                    step: entered_step.id.clone(),
                    instruction: entered_step.instruction.clone(),
                    rework: rework.clone(),
                },
            },
            (None, StepMode::Auto) => StepPhase::TurnDue {
                prompt: TurnPrompt::Instruction {
                    task_title: self.title.clone(),
                    instruction: entered_step.instruction.clone(),
                },
            },
            (None, StepMode::Dialog) => StepPhase::Idle,
        };
        self.activity = Activity::OnStep(StepVisit {
            step: *step,
            attempt: 1,
            attempts_allowed: u64::from(entered_step.max_attempts),
            phase,
        });
    }

    fn pass_step(&mut self) {
        let Some(visit) = self.visit_in(|phase| matches!(phase, StepPhase::Passing)) else {
            return;
        };
        let next_step = visit.step + 1;
        self.passed_steps += 1;
        self.remarks.clear();
        self.activity = if next_step < self.steps.len() {
            Activity::Entering {
                step: next_step,
                rework: None,
            }
        } else {
            Activity::Closing {
                outcome: TaskOutcome::Done,
            }
        };
    }

    fn return_to_step(&mut self, return_step_id: &str) {
        let Some(visit) = self.visit_in(|phase| matches!(phase, StepPhase::Returning)) else {
            return;
        };
        let Some(return_step) = self.steps.iter().position(|step| step.id == return_step_id) else {
            return;
        };
        let rejected_step = self.steps[visit.step].id.clone();
        *self
            .returns_by_rejecting_step
            .entry(rejected_step.clone())
            .or_default() += 1;
        self.returns += 1;
        self.activity = Activity::Entering {
            step: return_step,
            rework: Some(Rework {
                rejected_step,
                remarks: std::mem::take(&mut self.remarks),
            }),
        };
    }

    fn close(&mut self) {
        if let Activity::Closing { outcome } = self.activity {
            self.activity = Activity::Closed { outcome };
        }
    }

    fn finish_copy_script(&mut self, script: CopyScript, exit_code: Option<i32>) {
        let task_is_closed = matches!(self.activity, Activity::Closed { .. });
        self.copy = match (script, self.copy) {
            (CopyScript::Setup, CopyState::Unprepared | CopyState::SetupFailed)
                if !task_is_closed =>
            {
                if exit_code == Some(0) {
                    CopyState::Ready
                } else {
                    CopyState::SetupFailed
                }
            }
            (CopyScript::Teardown, CopyState::Ready | CopyState::SetupFailed) if task_is_closed => {
                CopyState::Folded
            }
            (_, copy_as_it_was) => copy_as_it_was,
        };
    }

    fn open_session(&mut self, occurrence: &Occurrence) {
        let task_is_open = matches!(
            self.activity,
            Activity::Entering { .. } | Activity::OnStep(_)
        );
        if let (true, Some(role)) = (task_is_open, &occurrence.role) {
            self.session = Some(Session {
                role: role.clone(),
                agent: occurrence.agent.clone(),
                model: occurrence.model.clone(),
            });
        }
    }

    fn start_turn(&mut self, occurrence: &Occurrence) {
        let next_turn = self.last_turn + 1;
        let turn_is_due = matches!(self.phase(), Some(StepPhase::TurnDue { .. }));
        if turn_is_due && occurrence.turn == Some(next_turn) {
            self.last_turn = next_turn;
            self.move_to(StepPhase::TurnRunning {
                turn: next_turn,
                started_at: occurrence.time,
                ready_signalled: false,
            });
        }
    }

    fn end_turn(&mut self, occurrence: &Occurrence) {
        let Some(StepPhase::TurnRunning {
            turn,
            started_at,
            ready_signalled,
        }) = self.phase().cloned()
        else {
            return;
        };
        if occurrence.turn != Some(turn) {
            return;
        }
        self.agent_milliseconds += milliseconds_between(started_at, occurrence.time);
        let phase = if ready_signalled {
            self.phase_after_ready_signal()
        } else {
            StepPhase::Idle
        };
        self.move_to(phase);
    }

    fn interrupt_turn(&mut self, occurrence: &Occurrence) {
        let (turn, ready_signalled, running_since) = match self.phase() {
            Some(StepPhase::TurnRunning {
                turn,
                started_at,
                ready_signalled,
            }) => (*turn, *ready_signalled, Some(*started_at)),
            Some(StepPhase::TurnOrphaned {
                turn,
                ready_signalled,
            }) => (*turn, *ready_signalled, None),
            _ => return,
        };
        if occurrence.turn != Some(turn) {
            return;
        }
        if let Some(started_at) = running_since {
            self.agent_milliseconds += milliseconds_between(started_at, occurrence.time);
        }
        self.session = None;
        let phase = if ready_signalled {
            self.phase_after_ready_signal()
        } else {
            self.phase_after_interruption()
        };
        self.move_to(phase);
    }

    fn accept_ready_signal(&mut self, source: SignalSource, occurrence: &Occurrence) {
        let phase = match (self.phase(), source) {
            (
                Some(StepPhase::TurnRunning {
                    turn, started_at, ..
                }),
                _,
            ) if source == SignalSource::Human || occurrence.turn == Some(*turn) => {
                StepPhase::TurnRunning {
                    turn: *turn,
                    started_at: *started_at,
                    ready_signalled: true,
                }
            }
            (Some(StepPhase::Idle), SignalSource::Human) => self.phase_after_ready_signal(),
            _ => return,
        };
        self.move_to(phase);
    }

    fn finish_gate_command(
        &mut self,
        command: &str,
        exit_code: Option<i32>,
        output: Option<&BodyReference>,
        occurrence: &Occurrence,
    ) {
        let command_passed = exit_code == Some(0);
        if self.runs_gate_attempt(occurrence.attempt) && !command_passed {
            self.move_to(StepPhase::GateRunning {
                failed_command: Some(FailedGateCommand {
                    command: command.to_owned(),
                    exit_code,
                    output: output.cloned(),
                }),
            });
        }
    }

    fn finish_gate(&mut self, passed: bool, occurrence: &Occurrence) {
        if !self.runs_gate_attempt(occurrence.attempt) {
            return;
        }
        let Some(StepVisit {
            attempt,
            attempts_allowed,
            phase: StepPhase::GateRunning { failed_command },
            ..
        }) = self.visit().cloned()
        else {
            return;
        };
        if passed {
            let phase = self.phase_after_green_gate();
            self.move_to(phase);
        } else if attempt >= attempts_allowed {
            self.move_to(StepPhase::AtAttemptCeiling { failed_command });
        } else {
            self.start_next_attempt_after(attempt, failed_command);
        }
    }

    fn add_remark(&mut self, text: &str, file: &Option<String>, line: Option<u32>) {
        if self.step_is_under_review() {
            self.remarks.push(Remark {
                text: text.to_owned(),
                place: file.as_ref().map(|file| RemarkPlace {
                    file: file.clone(),
                    line,
                }),
            });
        }
    }

    fn approve_step(&mut self) {
        if self.step_is_under_review() {
            self.move_to(StepPhase::Passing);
        }
    }

    fn reject_step(&mut self) {
        if self.step_is_under_review() {
            let phase = if self.returns_are_exhausted() {
                StepPhase::AtReturnCeiling
            } else {
                StepPhase::Returning
            };
            self.move_to(phase);
        }
    }

    fn raise_attention(&mut self, reason: AttentionReason, raised_by: u64, raised_at: Timestamp) {
        let is_what_the_task_waits_for = self.activity.attention_reason() == Some(reason);
        if self.open_attention.is_none() && is_what_the_task_waits_for {
            self.open_attention = Some(OpenAttention {
                raised_by,
                reason,
                raised_at,
            });
        }
    }

    fn resolve_attention(
        &mut self,
        raised_by: u64,
        choice: Option<CeilingChoice>,
        resolved_at: Timestamp,
    ) {
        let Some(open_attention) = self
            .open_attention
            .take_if(|open_attention| open_attention.raised_by == raised_by)
        else {
            return;
        };
        self.human_wait_milliseconds += milliseconds_between(open_attention.raised_at, resolved_at);
        match choice {
            Some(CeilingChoice::Continue) => self.continue_past_the_ceiling(),
            Some(CeilingChoice::Abandon) => self.abandon_at_the_ceiling(),
            None => {}
        }
    }

    fn continue_past_the_ceiling(&mut self) {
        let Some(visit) = self.visit().cloned() else {
            return;
        };
        let step = &self.steps[visit.step];
        match visit.phase {
            StepPhase::AtAttemptCeiling { failed_command } => {
                let more_attempts = u64::from(step.max_attempts).max(1);
                if let Activity::OnStep(visit) = &mut self.activity {
                    visit.attempts_allowed += more_attempts;
                }
                self.start_next_attempt_after(visit.attempt, failed_command);
            }
            StepPhase::AtReturnCeiling => {
                let more_returns = u64::from(step.max_returns.unwrap_or(0)).max(1);
                *self
                    .extra_returns_by_rejecting_step
                    .entry(step.id.clone())
                    .or_default() += more_returns;
                self.move_to(StepPhase::Returning);
            }
            _ => {}
        }
    }

    fn abandon_at_the_ceiling(&mut self) {
        let is_at_a_ceiling = matches!(
            self.phase(),
            Some(StepPhase::AtAttemptCeiling { .. } | StepPhase::AtReturnCeiling)
        );
        if is_at_a_ceiling {
            self.activity = Activity::Closing {
                outcome: TaskOutcome::Abandoned,
            };
        }
    }

    fn start_next_attempt_after(
        &mut self,
        failed_attempt: u64,
        failed_command: Option<FailedGateCommand>,
    ) {
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.attempt = failed_attempt + 1;
            visit.phase = StepPhase::TurnDue {
                prompt: TurnPrompt::GateFailure {
                    attempt: failed_attempt,
                    failed_command,
                },
            };
        }
    }

    fn phase_after_ready_signal(&self) -> StepPhase {
        match self.current_step() {
            Some(step) if !step.gate.is_empty() => StepPhase::GateRunning {
                failed_command: None,
            },
            _ => self.phase_after_green_gate(),
        }
    }

    fn phase_after_green_gate(&self) -> StepPhase {
        match self.current_step() {
            Some(step) if step.approval.is_some() => StepPhase::AwaitingApproval,
            _ => StepPhase::Passing,
        }
    }

    fn phase_after_interruption(&self) -> StepPhase {
        match self.current_step() {
            Some(step) if step.mode == StepMode::Auto => StepPhase::TurnDue {
                prompt: TurnPrompt::Interruption {
                    task_title: self.title.clone(),
                    instruction: step.instruction.clone(),
                },
            },
            _ => StepPhase::Idle,
        }
    }

    fn returns_are_exhausted(&self) -> bool {
        let Some(step) = self.current_step() else {
            return false;
        };
        let Some(max_returns) = step.max_returns else {
            return false;
        };
        let returns_made = self
            .returns_by_rejecting_step
            .get(&step.id)
            .copied()
            .unwrap_or(0);
        let extra_returns = self
            .extra_returns_by_rejecting_step
            .get(&step.id)
            .copied()
            .unwrap_or(0);
        returns_made >= u64::from(max_returns) + extra_returns
    }

    fn next_consequence(&self, time: Timestamp) -> Option<Occurrence> {
        let awaited_reason = self.activity.attention_reason();
        match &self.open_attention {
            Some(open_attention) if Some(open_attention.reason) != awaited_reason => {
                return Some(self.occurrence_on_current_step(
                    time,
                    EventKind::AttentionResolved {
                        raised: open_attention.raised_by,
                        choice: None,
                    },
                ));
            }
            None => {
                if let Some(reason) = awaited_reason {
                    return Some(
                        self.occurrence_on_current_step(
                            time,
                            EventKind::AttentionRaised { reason },
                        ),
                    );
                }
            }
            Some(_) => {}
        }
        match &self.activity {
            Activity::Entering { step, .. } => {
                Some(self.occurrence_on_step(time, *step, EventKind::StepEntered))
            }
            Activity::OnStep(visit) => match &visit.phase {
                StepPhase::TurnOrphaned { turn, .. } => {
                    Some(self.occurrence_of_turn(time, *turn, EventKind::TurnInterrupted))
                }
                StepPhase::Passing => {
                    Some(self.occurrence_on_current_step(time, EventKind::StepPassed))
                }
                StepPhase::Returning => Some(self.occurrence_on_current_step(
                    time,
                    EventKind::StepReturned {
                        to: self.steps[visit.step].return_step.clone(),
                    },
                )),
                _ => None,
            },
            Activity::Closing { outcome } => Some(self.occurrence(
                time,
                EventKind::TaskClosed {
                    outcome: *outcome,
                    steps: self.passed_steps,
                    returns: self.returns,
                    agent_milliseconds: self.agent_milliseconds,
                    human_wait_milliseconds: self.human_wait_milliseconds,
                },
            )),
            Activity::Closed { .. } => None,
        }
    }

    fn first_occurrence_of(
        &self,
        command: TaskCommand,
        time: Timestamp,
    ) -> Result<Occurrence, TaskCommandRefusal> {
        Ok(match command {
            TaskCommand::RecordCopyScript { script, exit_code } => {
                self.occurrence(time, EventKind::CopyScriptFinished { script, exit_code })
            }
            TaskCommand::RecordSessionOpened {
                role,
                agent,
                model,
                session,
            } => {
                let mut occurrence = self.occurrence(time, EventKind::SessionOpened { session });
                occurrence.role = Some(role);
                occurrence.agent = Some(agent);
                occurrence.model = model;
                occurrence
            }
            TaskCommand::RecordTurnStarted { turn } => {
                self.occurrence_of_turn(time, turn, EventKind::TurnStarted)
            }
            TaskCommand::RecordTurnEnded {
                turn,
                stop_reason,
                usage,
            } => {
                let mut occurrence =
                    self.occurrence_of_turn(time, turn, EventKind::TurnEnded { stop_reason });
                occurrence.usage = usage;
                occurrence.duration_milliseconds = self.milliseconds_of_running_turn(turn, time);
                occurrence
            }
            TaskCommand::RecordTurnInterrupted { turn } => {
                self.occurrence_of_turn(time, turn, EventKind::TurnInterrupted)
            }
            TaskCommand::SignalReady(ReadySignal::FromAgent { turn }) => self.occurrence_of_turn(
                time,
                turn,
                EventKind::ReadySignalled {
                    source: SignalSource::Agent,
                },
            ),
            TaskCommand::SignalReady(ReadySignal::FromHuman) => {
                self.refuse_when_closed()?;
                if !self.takes_the_ready_signal_of_the_human() {
                    return Err(TaskCommandRefusal::NotAwaitingReadySignal { task: self.number });
                }
                self.occurrence_on_current_step(
                    time,
                    EventKind::ReadySignalled {
                        source: SignalSource::Human,
                    },
                )
            }
            TaskCommand::RecordGateCommand {
                attempt,
                command,
                exit_code,
                duration_milliseconds,
            } => {
                let mut occurrence = self.occurrence_of_gate_attempt(
                    time,
                    attempt,
                    EventKind::GateCommandFinished { command, exit_code },
                );
                occurrence.duration_milliseconds = Some(duration_milliseconds);
                occurrence
            }
            TaskCommand::RecordGateFinished { attempt, passed } => {
                self.occurrence_of_gate_attempt(time, attempt, EventKind::GateFinished { passed })
            }
            TaskCommand::AddRemark(remark) => {
                self.refuse_unless_under_review()?;
                let (file, line) = match remark.place {
                    Some(place) => (Some(place.file), place.line),
                    None => (None, None),
                };
                self.occurrence_on_current_step(
                    time,
                    EventKind::RemarkAdded {
                        text: remark.text,
                        file,
                        line,
                    },
                )
            }
            TaskCommand::ApproveStep => {
                self.refuse_unless_under_review()?;
                self.occurrence_on_current_step(time, EventKind::StepApproved)
            }
            TaskCommand::RejectStep => {
                self.refuse_unless_under_review()?;
                self.occurrence_on_current_step(time, EventKind::StepRejected)
            }
            TaskCommand::AnswerCeiling { attention, choice } => {
                self.refuse_when_closed()?;
                if !self.waits_at_the_ceiling_raised_by(attention) {
                    return Err(TaskCommandRefusal::NoSuchCeilingDecision {
                        task: self.number,
                        attention,
                    });
                }
                self.occurrence_on_current_step(
                    time,
                    EventKind::AttentionResolved {
                        raised: attention,
                        choice: Some(choice),
                    },
                )
            }
        })
    }

    fn refuse_when_closed(&self) -> Result<(), TaskCommandRefusal> {
        match self.activity {
            Activity::Closing { .. } | Activity::Closed { .. } => {
                Err(TaskCommandRefusal::TaskClosed { task: self.number })
            }
            Activity::Entering { .. } | Activity::OnStep(_) => Ok(()),
        }
    }

    fn refuse_unless_under_review(&self) -> Result<(), TaskCommandRefusal> {
        self.refuse_when_closed()?;
        if self.step_is_under_review() {
            Ok(())
        } else {
            Err(TaskCommandRefusal::NoStepUnderReview { task: self.number })
        }
    }

    fn effects_of_visit(&self, visit: &StepVisit) -> Vec<Effect> {
        let step = &self.steps[visit.step];
        match &visit.phase {
            StepPhase::TurnDue { prompt } => {
                if self.session_serves(&step.role) {
                    vec![Effect::StartTurn {
                        step: step.id.clone(),
                        turn: self.last_turn + 1,
                        prompt: prompt.clone(),
                    }]
                } else {
                    vec![Effect::OpenSession {
                        role: step.role.clone(),
                    }]
                }
            }
            StepPhase::GateRunning { .. } => vec![Effect::RunGate {
                step: step.id.clone(),
                attempt: visit.attempt,
                commands: step.gate.clone(),
            }],
            _ => Vec::new(),
        }
    }

    fn session_serves(&self, role: &str) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.role == role)
    }

    fn visit(&self) -> Option<&StepVisit> {
        match &self.activity {
            Activity::OnStep(visit) => Some(visit),
            _ => None,
        }
    }

    fn visit_in(&self, is_expected_phase: impl FnOnce(&StepPhase) -> bool) -> Option<StepVisit> {
        self.visit()
            .filter(|visit| is_expected_phase(&visit.phase))
            .cloned()
    }

    fn phase(&self) -> Option<&StepPhase> {
        self.visit().map(|visit| &visit.phase)
    }

    fn move_to(&mut self, phase: StepPhase) {
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.phase = phase;
        }
    }

    fn step_is_under_review(&self) -> bool {
        matches!(self.phase(), Some(StepPhase::AwaitingApproval))
    }

    fn takes_the_ready_signal_of_the_human(&self) -> bool {
        matches!(
            self.phase(),
            Some(StepPhase::TurnRunning { .. } | StepPhase::Idle)
        )
    }

    fn waits_at_the_ceiling_raised_by(&self, attention: u64) -> bool {
        self.open_attention.as_ref().is_some_and(|open_attention| {
            open_attention.raised_by == attention
                && matches!(
                    open_attention.reason,
                    AttentionReason::AttemptCeiling | AttentionReason::ReturnCeiling
                )
        })
    }

    fn runs_gate_attempt(&self, attempt: Option<u64>) -> bool {
        self.visit().is_some_and(|visit| {
            matches!(visit.phase, StepPhase::GateRunning { .. }) && attempt == Some(visit.attempt)
        })
    }

    fn is_the_current_turn(&self, turn: u64) -> bool {
        match self.phase() {
            Some(StepPhase::TurnDue { .. }) => turn == self.last_turn + 1,
            Some(
                StepPhase::TurnRunning { turn: current, .. }
                | StepPhase::TurnOrphaned { turn: current, .. },
            ) => turn == *current,
            _ => false,
        }
    }

    fn milliseconds_of_running_turn(&self, turn: u64, ended_at: Timestamp) -> Option<u64> {
        match self.phase() {
            Some(StepPhase::TurnRunning {
                turn: current,
                started_at,
                ..
            }) if *current == turn => Some(milliseconds_between(*started_at, ended_at)),
            _ => None,
        }
    }

    fn occurrence(&self, time: Timestamp, kind: EventKind) -> Occurrence {
        let mut occurrence = Occurrence::new(time, kind);
        occurrence.task = Some(self.number);
        occurrence
    }

    fn occurrence_on_step(&self, time: Timestamp, step: usize, kind: EventKind) -> Occurrence {
        let mut occurrence = self.occurrence(time, kind);
        occurrence.step = Some(self.steps[step].id.clone());
        occurrence.role = Some(self.steps[step].role.clone());
        occurrence
    }

    fn occurrence_on_current_step(&self, time: Timestamp, kind: EventKind) -> Occurrence {
        match self.visit() {
            Some(visit) => self.occurrence_on_step(time, visit.step, kind),
            None => self.occurrence(time, kind),
        }
    }

    fn occurrence_of_turn(&self, time: Timestamp, turn: u64, kind: EventKind) -> Occurrence {
        let mut occurrence = if self.is_the_current_turn(turn) {
            let mut occurrence = self.occurrence_on_current_step(time, kind);
            if let Some(session) = &self.session {
                occurrence.agent = session.agent.clone();
                occurrence.model = session.model.clone();
            }
            occurrence
        } else {
            self.occurrence(time, kind)
        };
        occurrence.turn = Some(turn);
        occurrence
    }

    fn occurrence_of_gate_attempt(
        &self,
        time: Timestamp,
        attempt: u64,
        kind: EventKind,
    ) -> Occurrence {
        let mut occurrence = if self.runs_gate_attempt(Some(attempt)) {
            self.occurrence_on_current_step(time, kind)
        } else {
            self.occurrence(time, kind)
        };
        occurrence.attempt = Some(attempt);
        occurrence
    }
}

fn milliseconds_between(earlier: Timestamp, later: Timestamp) -> u64 {
    u64::try_from(later.duration_since(earlier).as_millis()).unwrap_or(0)
}
