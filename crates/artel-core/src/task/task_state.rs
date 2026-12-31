mod branch_check;
mod branch_sync;
mod change_of_steps;
mod leaving_a_step;
mod pause;
mod stack_return;
mod stack_snapshot;
mod step_condition;

use std::collections::BTreeMap;

use artel_proto::{
    AcceptedWork, AttentionReason, BodyReference, CheckKind, ContinuedTask, CopyScript, Event,
    EventKind, Occurrence, ProviderFailure, RestorePoint, SignalSource, StepMode, SyncMethod,
    SyncPolicy, TaskFinish, TaskOutcome, TaskStep, WrittenRemark,
};
use jiff::Timestamp;

use super::accepted_branch::AcceptedBranch;
use super::activity::Activity;
use super::asked_question::AskedQuestion;
use super::attention_subject::AttentionSubject;
use super::base_gate::BaseGate;
use super::branch_returns::BranchReturns;
use super::copy_state::CopyState;
use super::failed_engagement::FailedEngagement;
use super::known_test_count::KnownTestCount;
use super::message_queue::MessageQueue;
use super::open_attention::OpenAttention;
use super::provider_outage::ProviderOutage;
use super::quick_check::QuickCheck;
use super::session::Session;
use super::stack_return::StackReturn;
use super::standstill::Standstill;
use super::step_agent::StepAgent;
use super::step_check::StepCheck;
use super::step_phase::StepPhase;
use super::step_visit::StepVisit;
use super::sync_after_check::SyncAfterCheck;
use super::sync_decision::SyncDecision;
use super::task_plan::TaskPlan;
use super::test_count::TestCount;
use super::test_count_moment::TestCountMoment;
use super::turn_course::TurnCourse;
use super::turn_failure::TurnFailure;
use super::turn_signal::TurnSignal;
use super::unreturned_stack::UnreturnedStack;
use super::{
    BranchObstacle, Continuation, Effect, FailedCommand, HarnessNote, NewTask, QuestionAnswer,
    QueuedMessage, ReadySignal, Remark, Rework, SavedStackState, SessionOpening, StartOfWork,
    TaskCommand, TaskCommandRefusal, TestCountFinding, TurnPrompt,
};
use crate::attention::{
    AgentQuestion, AttentionAnswer, AttentionItem, AttentionMatter, DecisionOption, DecisionPoint,
    PermissionRequest,
};
use crate::settings::ProjectSettings;
use crate::workflow::WorkflowTemplate;

const SEQUENCE_NUMBER_BEFORE_THE_JOURNAL_ASSIGNS_ONE: u64 = 0;
const FAILED_TURNS_BEFORE_THE_HUMAN_IS_ASKED: u64 = 3;

#[derive(Debug, Clone, PartialEq)]
pub struct TaskState {
    number: u64,
    title: String,
    steps: Vec<TaskStep>,
    steps_set_by_event: u64,
    protected_paths: Vec<String>,
    base_gate_commands: Vec<String>,
    test_count_command: Option<String>,
    finish: Option<TaskFinish>,
    sync: Option<SyncPolicy>,
    sync_decision: Option<SyncDecision>,
    branch: Option<String>,
    main_branch: Option<String>,
    accepted_branch: AcceptedBranch,
    comparison_point: Option<String>,
    known_test_count: KnownTestCount,
    copy: CopyState,
    base_gate: BaseGate,
    has_a_stack_state: bool,
    stack_state: Option<SavedStackState>,
    stack_states_of_points: BTreeMap<RestorePoint, SavedStackState>,
    stack_return: Option<StackReturn>,
    unreturned_stack: Option<UnreturnedStack>,
    session: Option<Session>,
    last_turn: u64,
    activity: Activity,
    attentions: Vec<OpenAttention>,
    waiting_for_the_human_since: Option<Timestamp>,
    questions: Vec<AskedQuestion>,
    asked_questions: u64,
    permission_requests: Vec<PermissionRequest>,
    answers_to_deliver: Vec<QuestionAnswer>,
    messages: MessageQueue,
    red_commands_of_the_last_quick_check: Vec<FailedCommand>,
    remarks: Vec<Remark>,
    returns_by_rejecting_step: BTreeMap<String, u64>,
    extra_returns_by_rejecting_step: BTreeMap<String, u64>,
    paused: bool,
    passed_steps: u64,
    returns: u64,
    agent_milliseconds: u64,
    human_wait_milliseconds: u64,
}

impl TaskState {
    pub fn creation(
        new_task: NewTask,
        template: &WorkflowTemplate,
        project_settings: &ProjectSettings,
        time: Timestamp,
    ) -> Vec<Occurrence> {
        let NewTask {
            number,
            title,
            existing_branch,
            continuation,
        } = new_task;
        let (continues, remarks) = match continuation {
            Some(Continuation { continues, remarks }) => (Some(continues), remarks),
            None => (None, Vec::new()),
        };
        let accepted_work = accepted_work_of(continues.as_ref());
        let plan = TaskPlan {
            title,
            steps: template
                .steps()
                .iter()
                .map(|step| step.task_step(project_settings.quick_check()))
                .collect(),
            protected_paths: project_settings.protected_paths().to_vec(),
            base_gate_commands: if accepted_work.is_none() {
                template.base_gate()
            } else {
                Vec::new()
            },
            test_count_command: project_settings
                .test_count_command()
                .filter(|_| template.has_a_gate())
                .map(str::to_owned),
            finish: Some(project_settings.finish()),
            sync: Some(project_settings.sync()),
            accepted_work,
            has_a_stack_state: project_settings.stack_state_commands().is_some(),
        };
        let state = Self::new(number, plan.clone());
        let created = state.occurrence(
            time,
            EventKind::TaskCreated {
                title: plan.title,
                workflow: template.name().to_owned(),
                steps: plan.steps,
                protect: plan.protected_paths,
                base_gate: plan.base_gate_commands,
                count: plan.test_count_command,
                finish: plan.finish,
                sync: plan.sync,
                branch: existing_branch,
                continues,
                remarks: remarks.into_iter().map(WrittenRemark::from).collect(),
                stack_state: plan.has_a_stack_state,
            },
        );
        let mut occurrences = vec![created];
        occurrences.extend(state.consequences(time, StartOfWork::Allowed));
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
        start_of_work: StartOfWork,
    ) -> Result<Vec<Occurrence>, TaskCommandRefusal> {
        let Some(first_occurrence) = self.first_occurrence_of(command, time)? else {
            return Ok(Vec::new());
        };
        let mut state = self.clone();
        state.apply_not_recorded_yet(&first_occurrence);
        let mut occurrences = vec![first_occurrence];
        occurrences.extend(state.consequences(time, start_of_work));
        Ok(occurrences)
    }

    pub fn consequences(&self, time: Timestamp, start_of_work: StartOfWork) -> Vec<Occurrence> {
        let mut state = self.clone();
        let mut consequences = Vec::new();
        while let Some(consequence) = state.next_consequence(time, start_of_work) {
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

    pub fn session_opening(&self) -> Option<SessionOpening> {
        self.visit().map(|visit| self.session_opening_of(visit))
    }

    pub fn pending_effects(&self) -> Vec<Effect> {
        match (&self.activity, &self.copy) {
            (Activity::Closed { .. }, CopyState::Ready | CopyState::SetupFailed { .. }) => {
                vec![Effect::FoldCopy]
            }
            (Activity::Entering { .. } | Activity::OnStep(_), CopyState::Unprepared) => {
                vec![Effect::PrepareCopy]
            }
            (Activity::OnStep(_), CopyState::Ready) if self.holds_the_step_for_a_restore() => {
                self.effects_of_the_restore()
            }
            (Activity::OnStep(visit), CopyState::Ready) => match self.base_gate {
                BaseGate::Due { .. } => vec![Effect::RunBaseGate {
                    commands: self.base_gate_commands.clone(),
                }],
                BaseGate::CountDue { .. } => self.count_of_tests_to_run().into_iter().collect(),
                BaseGate::Red { .. } => Vec::new(),
                BaseGate::Settled => self.effects_of_visit(visit),
            },
            _ => Vec::new(),
        }
    }

    pub fn attention_items(&self) -> Vec<AttentionItem> {
        self.attentions
            .iter()
            .filter_map(|open_attention| {
                let matter = self.matter_of(&open_attention.subject)?;
                Some(AttentionItem {
                    task: self.number,
                    number: open_attention.raised_by,
                    step: self.current_step().map(|step| step.id.clone()),
                    matter,
                })
            })
            .collect()
    }

    pub fn queued_messages(&self) -> Vec<&QueuedMessage> {
        self.messages.unsent().collect()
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

    pub fn current_mode(&self) -> Option<StepMode> {
        self.visit().map(|visit| visit.mode)
    }

    pub fn attempt(&self) -> Option<u64> {
        self.visit().map(|visit| visit.attempt)
    }

    pub fn last_turn(&self) -> u64 {
        self.last_turn
    }

    pub fn refuses_the_sync_with(&self, main_commit: &str) -> bool {
        self.decision_about(main_commit)
            .is_some_and(SyncDecision::is_a_refusal)
    }

    pub fn remarks(&self) -> &[Remark] {
        &self.remarks
    }

    pub fn accepted_work(&self) -> AcceptedWork {
        self.known_test_count
            .accepted_with(self.comparison_point.clone())
    }

    pub fn outcome(&self) -> Option<TaskOutcome> {
        match self.activity {
            Activity::Closed { outcome, .. } => Some(outcome),
            _ => None,
        }
    }

    fn new(number: u64, plan: TaskPlan) -> Self {
        let TaskPlan {
            title,
            steps,
            protected_paths,
            base_gate_commands,
            test_count_command,
            finish,
            sync,
            accepted_work,
            has_a_stack_state,
        } = plan;
        let known_test_count = accepted_work
            .as_ref()
            .map(KnownTestCount::taken_over_with)
            .unwrap_or_default();
        let counts_tests_at_the_base = test_count_command.is_some() && !known_test_count.is_known();
        let activity = if steps.is_empty() {
            Activity::Closing {
                outcome: TaskOutcome::Done,
            }
        } else {
            Activity::Entering {
                step: 0,
                opening_notes: Vec::new(),
                checks_the_condition: true,
            }
        };
        Self {
            number,
            title,
            steps,
            steps_set_by_event: SEQUENCE_NUMBER_BEFORE_THE_JOURNAL_ASSIGNS_ONE,
            protected_paths,
            finish,
            sync,
            sync_decision: None,
            branch: None,
            main_branch: None,
            accepted_branch: AcceptedBranch::default(),
            comparison_point: accepted_work.and_then(|accepted_work| accepted_work.commit),
            known_test_count,
            copy: CopyState::Unprepared,
            base_gate: BaseGate::not_run_yet(&base_gate_commands, counts_tests_at_the_base),
            base_gate_commands,
            test_count_command,
            has_a_stack_state,
            stack_state: None,
            stack_states_of_points: BTreeMap::new(),
            stack_return: None,
            unreturned_stack: None,
            session: None,
            last_turn: 0,
            activity,
            attentions: Vec::new(),
            waiting_for_the_human_since: None,
            questions: Vec::new(),
            asked_questions: 0,
            permission_requests: Vec::new(),
            answers_to_deliver: Vec::new(),
            messages: MessageQueue::default(),
            red_commands_of_the_last_quick_check: Vec::new(),
            remarks: Vec::new(),
            returns_by_rejecting_step: BTreeMap::new(),
            extra_returns_by_rejecting_step: BTreeMap::new(),
            paused: false,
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
            EventKind::TaskCreated {
                title,
                steps,
                protect,
                base_gate,
                count,
                finish,
                sync,
                continues,
                stack_state,
                ..
            } => Some(Self {
                steps_set_by_event: event.sequence_number,
                ..Self::new(
                    number,
                    TaskPlan {
                        title: title.clone(),
                        steps: steps.clone(),
                        protected_paths: protect.clone(),
                        base_gate_commands: base_gate.clone(),
                        test_count_command: count.clone(),
                        finish: *finish,
                        sync: *sync,
                        accepted_work: accepted_work_of(continues.as_ref()),
                        has_a_stack_state: *stack_state,
                    },
                )
            }),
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
        if matches!(occurrence.kind, EventKind::DaemonStarted { .. }) {
            self.lose_the_processes_of_the_previous_daemon();
            return;
        }
        let is_about_the_whole_project =
            matches!(occurrence.kind, EventKind::UnverifiedJournalAccepted { .. });
        if !is_about_the_whole_project && occurrence.task != Some(self.number) {
            return;
        }
        match &occurrence.kind {
            EventKind::UnverifiedJournalAccepted { .. } => {
                self.read_the_messages_that_came_while_the_closing_waited();
            }
            EventKind::StepEntered => self.enter_step(occurrence, sequence_number),
            EventKind::StepPassed => self.pass_step(),
            EventKind::StepReturned { .. } if self.is_leaving_the_step() => {
                self.return_as_the_human_asked();
            }
            EventKind::StepReturned { to } => self.return_to_step(to),
            EventKind::StepLeaveRequested(leave) => self.request_the_leave(leave, occurrence),
            EventKind::StepSkipped { .. } => self.skip_step(),
            EventKind::StepsChanged { steps } => self.change_steps(steps, sequence_number),
            EventKind::TaskPaused => self.pause(),
            EventKind::TaskResumed => self.resume(),
            EventKind::TaskClosed { outcome, .. } => {
                self.close(*outcome, occurrence.time, sequence_number);
            }
            EventKind::CopyCreated {
                branch,
                base_branch,
                ..
            } => {
                self.branch = Some(branch.clone());
                self.main_branch.clone_from(base_branch);
            }
            EventKind::CopyScriptFinished {
                script,
                exit_code,
                timed_out,
            } => {
                self.finish_copy_script(*script, *exit_code, *timed_out, body);
            }
            EventKind::SessionOpened { session } => self.open_session(session, occurrence),
            EventKind::EngagementFailed {
                reason,
                next_turn_at: None,
            } => self.leave_the_due_turn_without_an_agent(reason, body, occurrence),
            EventKind::EngagementFailed {
                next_turn_at: Some(next_turn_at),
                ..
            } => self.pause_without_a_stand_in(*next_turn_at, occurrence),
            EventKind::ToolsConnected => self.connect_tools(),
            EventKind::TurnStarted => self.start_turn(occurrence),
            EventKind::TurnEnded { .. } => self.end_turn(occurrence),
            EventKind::TurnTimedOut => self.let_the_turn_time_out(occurrence),
            EventKind::TurnInterrupted {
                failure,
                next_agent,
                next_turn_at,
            } => self.interrupt_turn(
                TurnFailure {
                    text: body,
                    of_the_provider: *failure,
                    next_agent: next_agent.as_deref(),
                    next_turn_at: *next_turn_at,
                },
                occurrence,
            ),
            EventKind::ProviderPauseEnded => self.end_the_provider_pause(),
            EventKind::ToolCall { .. } | EventKind::ToolStepDone => {
                self.see_the_agent_at_work(occurrence);
            }
            EventKind::TurnStopped => self.request_the_stop_of_turn(occurrence),
            EventKind::ReadySignalled { source } => self.accept_ready_signal(*source, occurrence),
            EventKind::ToolAsk {
                question,
                options,
                recommended,
                rationale,
            } => self.take_question(
                AgentQuestion {
                    question: question.clone(),
                    options: options.clone(),
                    recommended: recommended.clone(),
                    rationale: rationale.clone(),
                },
                occurrence,
            ),
            EventKind::ToolBlocked { reason } => self.take_blocked_signal(reason, occurrence),
            EventKind::PermissionRequested {
                request,
                description,
                options,
            } => self.take_permission_request(
                PermissionRequest {
                    request: request.clone(),
                    description: description.clone(),
                    options: options.clone(),
                },
                occurrence,
            ),
            EventKind::PermissionDecided { request, .. } => self.settle_permission_request(request),
            EventKind::GateCommandFinished {
                command,
                exit_code,
                timed_out,
            } => {
                let failed_command = FailedCommand {
                    command: command.clone(),
                    exit_code: *exit_code,
                    timed_out: *timed_out,
                    output: body.cloned(),
                };
                if *exit_code != Some(0) {
                    self.fail_gate_command(failed_command, occurrence);
                }
            }
            EventKind::GateFinished { passed } => self.finish_gate(*passed, occurrence),
            EventKind::GateCancelled => self.cancel_gate(occurrence),
            EventKind::CheckCommandFinished {
                check: CheckKind::Quick,
                command,
                exit_code,
                timed_out: false,
                ..
            } if *exit_code != Some(0) => self.fail_quick_check_command(
                FailedCommand {
                    command: command.clone(),
                    exit_code: *exit_code,
                    timed_out: false,
                    output: body.cloned(),
                },
                occurrence,
            ),
            EventKind::CheckFinished {
                check: CheckKind::Quick,
                ..
            } => self.finish_quick_check(occurrence),
            EventKind::CheckCancelled {
                check: CheckKind::Quick,
            } => self.cancel_quick_check(occurrence),
            EventKind::CheckCommandFinished {
                check: CheckKind::BaseGate,
                command,
                exit_code,
                timed_out,
                ..
            } if *exit_code != Some(0) => self.fail_base_gate_command(
                FailedCommand {
                    command: command.clone(),
                    exit_code: *exit_code,
                    timed_out: *timed_out,
                    output: body.cloned(),
                },
                occurrence,
            ),
            EventKind::CheckFinished {
                check: CheckKind::BaseGate,
                ..
            } => self.finish_base_gate(occurrence),
            EventKind::CheckCancelled {
                check: CheckKind::BaseGate,
            } => self.skip_base_gate(occurrence),
            EventKind::CheckCommandFinished {
                check: CheckKind::Condition,
                command,
                exit_code,
                timed_out,
                ..
            } if *exit_code != Some(0) => self.fail_condition_command(
                FailedCommand {
                    command: command.clone(),
                    exit_code: *exit_code,
                    timed_out: *timed_out,
                    output: body.cloned(),
                },
                occurrence,
            ),
            EventKind::CheckFinished {
                check: CheckKind::Condition,
                ..
            } => self.finish_condition(occurrence),
            EventKind::CheckCancelled {
                check: CheckKind::Condition,
            } => self.cancel_condition(occurrence),
            EventKind::CheckCommandFinished {
                check: CheckKind::StackSnapshot,
                command,
                exit_code,
                timed_out,
                ..
            } if *exit_code != Some(0) => self.fail_stack_snapshot_command(
                FailedCommand {
                    command: command.clone(),
                    exit_code: *exit_code,
                    timed_out: *timed_out,
                    output: body.cloned(),
                },
                occurrence,
            ),
            EventKind::CheckFinished {
                check: CheckKind::StackSnapshot,
                passed,
            } => self.finish_stack_snapshot(*passed, occurrence),
            EventKind::CheckCancelled {
                check: CheckKind::StackSnapshot,
            } => self.cancel_stack_snapshot(occurrence),
            EventKind::CheckCommandFinished {
                check: CheckKind::StackRestore,
                command,
                exit_code,
                timed_out,
                ..
            } if *exit_code != Some(0) => self.fail_stack_restore_command(
                FailedCommand {
                    command: command.clone(),
                    exit_code: *exit_code,
                    timed_out: *timed_out,
                    output: body.cloned(),
                },
                occurrence,
            ),
            EventKind::CheckFinished {
                check: CheckKind::StackRestore,
                passed,
            } => self.finish_stack_restore(*passed, occurrence),
            EventKind::CheckCancelled {
                check: CheckKind::StackRestore,
            } => self.cancel_stack_restore(occurrence),
            EventKind::RestoreRequested { to } => self.begin_the_restore(*to, sequence_number),
            EventKind::RestoreCancelled => self.end_the_cancelled_restore(),
            EventKind::CheckCommandFinished {
                check: CheckKind::TestCount,
                command,
                exit_code,
                timed_out,
                tests,
            } => {
                let test_count = match tests {
                    Some(tests) => TestCount::Known(*tests),
                    None => TestCount::Unknown(FailedCommand {
                        command: command.clone(),
                        exit_code: *exit_code,
                        timed_out: *timed_out,
                        output: body.cloned(),
                    }),
                };
                self.take_test_count(test_count, occurrence);
            }
            EventKind::CheckFinished {
                check: CheckKind::TestCount,
                ..
            } => self.finish_test_count(occurrence),
            EventKind::CheckCancelled {
                check: CheckKind::TestCount,
            } => self.cancel_test_count(occurrence),
            EventKind::CheckpointSaved { reference, commit } => {
                self.keep_the_previous_files_at(reference);
                if let Some(commit) = commit {
                    self.set_the_first_comparison_point(commit);
                }
            }
            EventKind::CheckpointRestored { .. } => self.go_on_from_the_returned_files(),
            EventKind::BranchChecked(checked_branch) => {
                self.finish_branch_check(checked_branch, occurrence);
            }
            EventKind::BranchSyncCancelled => self.cancel_branch_sync(occurrence),
            EventKind::BranchSyncFinished(finished_sync) => {
                self.finish_branch_sync(finished_sync, body, occurrence);
            }
            EventKind::StepChecked {
                commit,
                protected_files,
                uncommitted,
            } => self.finish_step_check(
                commit,
                protected_files,
                uncommitted.as_deref().unwrap_or_default(),
                occurrence,
            ),
            EventKind::MessageQueued { delivery } => {
                self.messages
                    .queue(sequence_number, *delivery, body.cloned());
            }
            EventKind::MessageEdited { message } => self.messages.edit(*message, body.cloned()),
            EventKind::MessageRemoved { message } => self.messages.remove_unsent(*message),
            EventKind::MessageDelivered { message } => self.messages.confirm_delivery(*message),
            EventKind::ModeSwitched { mode } => self.switch_mode(*mode),
            EventKind::RemarkAdded(remark) => self.add_remark(Remark::from(remark)),
            EventKind::StepApproved => self.approve_step(),
            EventKind::StepRejected => self.reject_step(),
            EventKind::AttentionRaised { reason } => {
                if *reason == AttentionReason::RestoreHeld {
                    self.stand_at_the_unreturned_files(body);
                }
                self.raise_attention(*reason, sequence_number);
            }
            EventKind::AttentionResolved {
                raised,
                choice,
                text,
            } => {
                self.resolve_attention(
                    *raised,
                    choice.as_deref(),
                    text.as_deref(),
                    occurrence.time,
                );
            }
            EventKind::DaemonStarted { .. }
            | EventKind::DaemonStopped
            | EventKind::ProjectRegistered { .. }
            | EventKind::SettingsChanged { .. }
            | EventKind::JournalRepaired { .. }
            | EventKind::ForeignLinesFound { .. }
            | EventKind::ForeignLinesSeen { .. }
            | EventKind::UnverifiedJournalFound { .. }
            | EventKind::UnacceptedFilesFound { .. }
            | EventKind::UnacceptedFilesDecided { .. }
            | EventKind::OperatorChannelRefused { .. }
            | EventKind::TaskCreated { .. }
            | EventKind::CopyRemoved { .. }
            | EventKind::CopyKept { .. }
            | EventKind::BranchSyncStarted { .. }
            | EventKind::GateStarted { .. }
            | EventKind::CheckCommandStarted { .. }
            | EventKind::CheckCommandFinished { .. }
            | EventKind::CheckFinished {
                check: CheckKind::Readiness,
                ..
            }
            | EventKind::CheckCancelled {
                check: CheckKind::Readiness,
            }
            | EventKind::AgentStarted { .. }
            | EventKind::AgentKeeperLost { .. }
            | EventKind::UnknownProcessesFound { .. }
            | EventKind::LeftProcessesDecided { .. }
            | EventKind::AgentCapabilities { .. }
            | EventKind::PermissionModeSet { .. }
            | EventKind::PermissionModeChanged { .. }
            | EventKind::AgentRejected { .. }
            | EventKind::SessionLoaded { .. }
            | EventKind::AgentMessage
            | EventKind::ReadinessStarted
            | EventKind::ReadinessPointsFound(_)
            | EventKind::ReadinessRunsPlanned(_)
            | EventKind::ReadinessStageStarted { .. }
            | EventKind::ReadinessFinished(_)
            | EventKind::ReadinessCancelled { .. }
            | EventKind::Unrecognized => {}
        }
        self.go_on_with_the_skip_of_the_last_step();
        self.save_the_stack_before_the_work_of_the_step();
        self.forget_the_failed_engagement_unless_a_turn_is_due();
        self.count_the_wait_for_the_human(occurrence.time);
    }

    fn lose_the_processes_of_the_previous_daemon(&mut self) {
        self.session = None;
        self.run_the_cut_commands_of_the_restore_again();
        match &mut self.base_gate {
            BaseGate::Due { red_commands } => red_commands.clear(),
            BaseGate::CountDue { test_count, .. } => *test_count = None,
            BaseGate::Red { .. } | BaseGate::Settled => {}
        }
        match self.phase().cloned() {
            Some(StepPhase::ConditionRunning { .. }) => {
                self.move_to(StepPhase::ConditionRunning {
                    failed_command: None,
                });
            }
            Some(StepPhase::StackSnapshotRunning { then, .. }) => {
                self.move_to(StepPhase::StackSnapshotRunning {
                    failed_command: None,
                    then,
                });
            }
            Some(StepPhase::TurnRunning { turn, course, .. }) => {
                self.move_to(StepPhase::TurnOrphaned { turn, course });
            }
            Some(StepPhase::QuickCheckRunning(quick_check)) => {
                self.move_to(StepPhase::QuickCheckRunning(QuickCheck {
                    red_commands: Vec::new(),
                    ..quick_check
                }));
            }
            Some(StepPhase::CountingTests { moment, .. }) => {
                self.move_to(StepPhase::CountingTests {
                    moment,
                    test_count: None,
                });
            }
            Some(StepPhase::BranchSyncRunning { .. }) => {
                self.move_to(StepPhase::BranchCheckRunning {
                    sync: SyncAfterCheck::AsDecided,
                });
            }
            _ => {}
        }
    }

    fn enter_step(&mut self, occurrence: &Occurrence, sequence_number: u64) {
        let Activity::Entering {
            step,
            opening_notes,
            checks_the_condition,
        } = &self.activity
        else {
            return;
        };
        let entered_step = &self.steps[*step];
        if occurrence.step.as_deref() != Some(entered_step.id.as_str()) {
            return;
        }
        let instruction = HarnessNote::Instruction {
            task_title: self.title.clone(),
            instruction: entered_step.instruction.clone(),
        };
        let phase = if *checks_the_condition && !entered_step.when.is_empty() {
            StepPhase::ConditionRunning {
                failed_command: None,
            }
        } else {
            StepPhase::QUIET
        };
        self.activity = Activity::OnStep(Box::new(StepVisit {
            step: *step,
            entered_by_event: sequence_number,
            mode: entered_step.mode,
            attempt: 1,
            attempts_allowed: u64::from(entered_step.max_attempts),
            reminded: false,
            failed_turns_in_a_row: 0,
            notes: opening_notes.iter().cloned().chain([instruction]).collect(),
            phase,
            failed_engagement: None,
            agent_of_the_step: None,
            provider_outage: None,
            branch_returns: BranchReturns::default(),
            approval_in_force: None,
            branch_check_after_the_gate: None,
            leave: None,
            stack_is_to_be_saved: self.has_a_stack_state,
        }));
        self.stack_state = None;
        if let Some(session) = &mut self.session {
            session.awaits_a_new_choice_of_the_agent = session.stands_in_for_a_refused_agent;
        }
    }

    fn set_the_first_comparison_point(&mut self, commit: &str) {
        if self.comparison_point.is_none() {
            self.comparison_point = Some(commit.to_owned());
        }
    }

    fn pass_step(&mut self) {
        let Some(StepVisit {
            step,
            phase: StepPhase::Passing(accepted),
            ..
        }) = self.visit().cloned()
        else {
            return;
        };
        self.compare_from_now_on_with(&accepted);
        let next_step = step + 1;
        self.passed_steps += 1;
        self.remarks.clear();
        self.activity = if next_step < self.steps.len() {
            Activity::Entering {
                step: next_step,
                opening_notes: Vec::new(),
                checks_the_condition: true,
            }
        } else {
            Activity::Closing {
                outcome: TaskOutcome::Done,
            }
        };
    }

    fn compare_from_now_on_with(&mut self, accepted: &StepCheck) {
        if accepted.commit.is_some() {
            self.comparison_point.clone_from(&accepted.commit);
        }
        if let Some(test_count) = &accepted.test_count {
            self.known_test_count.accept(test_count);
        }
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
            opening_notes: vec![HarnessNote::Rework {
                step: return_step_id.to_owned(),
                rework: Rework {
                    rejected_step,
                    remarks: std::mem::take(&mut self.remarks),
                },
            }],
            checks_the_condition: false,
        };
    }

    fn close(&mut self, outcome: TaskOutcome, closed_at: Timestamp, by_event: u64) {
        let closes_the_task = match self.activity {
            Activity::Closing { outcome: awaited } => {
                awaited == outcome || outcome == TaskOutcome::Abandoned
            }
            Activity::Entering { .. } | Activity::OnStep(_) => outcome == TaskOutcome::Abandoned,
            Activity::Closed { .. } => false,
        };
        if !closes_the_task {
            return;
        }
        self.agent_milliseconds = self.agent_milliseconds_until(closed_at);
        self.activity = Activity::Closed { outcome, by_event };
        self.paused = false;
        self.forget_the_restore();
        self.stack_state = None;
        self.attentions.clear();
        self.questions.clear();
        self.permission_requests.clear();
    }

    fn finish_copy_script(
        &mut self,
        script: CopyScript,
        exit_code: Option<i32>,
        timed_out: bool,
        output: Option<&BodyReference>,
    ) {
        let task_is_closed = matches!(self.activity, Activity::Closed { .. });
        let copy_before = self.copy.clone();
        self.copy = match (script, copy_before) {
            (CopyScript::Setup, CopyState::Unprepared) => {
                if exit_code == Some(0) {
                    CopyState::Ready
                } else {
                    CopyState::SetupFailed {
                        exit_code,
                        timed_out,
                        output: output.cloned(),
                    }
                }
            }
            (CopyScript::Teardown, CopyState::Ready | CopyState::SetupFailed { .. })
                if task_is_closed =>
            {
                CopyState::Folded
            }
            (_, copy_as_it_was) => copy_as_it_was,
        };
    }

    fn fail_base_gate_command(&mut self, red_command: FailedCommand, occurrence: &Occurrence) {
        if self.runs_the_base_gate_of(occurrence)
            && let BaseGate::Due { red_commands } = &mut self.base_gate
        {
            red_commands.push(red_command);
        }
    }

    fn finish_base_gate(&mut self, occurrence: &Occurrence) {
        if self.runs_the_base_gate_of(occurrence)
            && let BaseGate::Due { red_commands } = &mut self.base_gate
        {
            self.base_gate = BaseGate::after_the_commands(
                std::mem::take(red_commands),
                self.test_count_command.is_some(),
            );
        }
    }

    fn skip_base_gate(&mut self, occurrence: &Occurrence) {
        if self.runs_the_base_gate_of(occurrence) {
            self.base_gate =
                BaseGate::after_the_commands(Vec::new(), self.test_count_command.is_some());
        }
    }

    fn take_test_count(&mut self, counted: TestCount, occurrence: &Occurrence) {
        if !self.runs_the_test_count_of(occurrence) {
            return;
        }
        if let BaseGate::CountDue { test_count, .. } = &mut self.base_gate {
            *test_count = Some(counted);
        } else if let Some(StepPhase::CountingTests { moment, .. }) = self.phase().cloned() {
            self.move_to(StepPhase::CountingTests {
                moment,
                test_count: Some(counted),
            });
        }
    }

    fn finish_test_count(&mut self, occurrence: &Occurrence) {
        if !self.runs_the_test_count_of(occurrence) {
            return;
        }
        if let BaseGate::CountDue {
            red_commands,
            test_count: Some(test_count),
        } = self.base_gate.clone()
        {
            self.known_test_count.accept(&test_count);
            self.base_gate = BaseGate::with_result(red_commands, test_count.into_failed_count());
        } else if let Some(StepPhase::CountingTests {
            moment,
            test_count: Some(test_count),
        }) = self.phase().cloned()
        {
            match moment {
                TestCountMoment::AfterTheGate if self.holds_unsent_messages() => {
                    self.set_the_end_of_the_step_aside();
                }
                TestCountMoment::AfterTheGate => {
                    let phase = self.phase_at_the_end_of_the_step(Some(test_count));
                    self.move_to(phase);
                }
                TestCountMoment::BeforeTheSync {
                    method,
                    main_commit,
                } => self.start_the_counted_sync(method, main_commit, &test_count),
                TestCountMoment::AfterTheSync {
                    main_commit,
                    tests_before,
                } => self.end_the_counted_sync(&main_commit, tests_before, &test_count),
            }
        }
    }

    fn cancel_test_count(&mut self, occurrence: &Occurrence) {
        if !self.runs_the_test_count_of(occurrence) {
            return;
        }
        if let BaseGate::CountDue { red_commands, .. } = &mut self.base_gate {
            self.base_gate = BaseGate::with_result(std::mem::take(red_commands), None);
        } else if let Some(StepPhase::CountingTests { moment, .. }) = self.phase().cloned() {
            match moment {
                TestCountMoment::AfterTheGate => self.let_the_green_gate_run_once_more(),
                TestCountMoment::BeforeTheSync { .. } => {}
                TestCountMoment::AfterTheSync { main_commit, .. } => {
                    self.known_test_count.leave_the_sync_uncounted(&main_commit);
                }
            }
            self.move_to(StepPhase::QUIET);
        }
    }

    fn open_session(&mut self, id: &str, occurrence: &Occurrence) {
        if let (true, Some(role)) = (self.is_open(), &occurrence.role) {
            let keeps_the_connected_tools = self
                .session
                .as_ref()
                .is_some_and(|live_session| live_session.id == id && live_session.tools_connected);
            self.session = Some(Session {
                id: id.to_owned(),
                role: role.clone(),
                agent: occurrence.agent.clone(),
                model: occurrence.model.clone(),
                tools_connected: keeps_the_connected_tools,
                stands_in_for_a_refused_agent: self
                    .is_a_stand_in_on_this_step(occurrence.agent.as_deref()),
                awaits_a_new_choice_of_the_agent: false,
            });
            self.release_the_step_from_an_agent_other_than(occurrence.agent.as_deref());
        }
    }

    fn release_the_step_from_an_agent_other_than(&mut self, engaged_agent: Option<&str>) {
        if let Activity::OnStep(visit) = &mut self.activity {
            visit
                .agent_of_the_step
                .take_if(|step_agent| engaged_agent != Some(step_agent.name.as_str()));
        }
    }

    fn is_a_stand_in_on_this_step(&self, agent: Option<&str>) -> bool {
        self.visit().is_some_and(|visit| {
            let works_as_a_stand_in = visit.agent_of_the_step.as_ref().is_some_and(|step_agent| {
                step_agent.stands_in_for_a_refused_agent && agent == Some(step_agent.name.as_str())
            });
            works_as_a_stand_in || !refused_agents_of(visit).is_empty()
        })
    }

    fn leave_the_due_turn_without_an_agent(
        &mut self,
        reason: &str,
        rejections: Option<&BodyReference>,
        occurrence: &Occurrence,
    ) {
        let is_the_role_of_the_step = self.is_the_role_of_the_step(occurrence.role.as_deref());
        if let Activity::OnStep(visit) = &mut self.activity
            && is_the_role_of_the_step
        {
            visit.failed_engagement = Some(FailedEngagement {
                reason: reason.to_owned(),
                rejections: rejections.cloned(),
            });
        }
    }

    fn pause_without_a_stand_in(&mut self, next_turn_at: Timestamp, occurrence: &Occurrence) {
        let is_the_role_of_the_step = self.is_the_role_of_the_step(occurrence.role.as_deref());
        if let Activity::OnStep(visit) = &mut self.activity
            && let Some(outage) = &mut visit.provider_outage
            && matches!(visit.phase, StepPhase::Standing { .. })
            && is_the_role_of_the_step
        {
            outage.last_until(occurrence.time);
            outage.begin_a_pause();
            visit.phase = StepPhase::Standing {
                cause: Standstill::ProviderPause {
                    until: next_turn_at,
                },
            };
        }
    }

    fn end_the_provider_pause(&mut self) {
        if matches!(
            self.phase(),
            Some(StepPhase::Standing {
                cause: Standstill::ProviderPause { .. },
            })
        ) {
            self.move_to(StepPhase::QUIET);
        }
    }

    fn see_the_agent_at_work(&mut self, occurrence: &Occurrence) {
        if !self.is_written_on_the_current_step(occurrence) {
            return;
        }
        if let Some(course) = self.course_of_the_running_turn(occurrence.turn) {
            course.last_tool_call_at = Some(occurrence.time);
            self.keep_the_step_with_its_working_agent();
        }
    }

    fn keep_the_step_with_its_working_agent(&mut self) {
        let working_agent = self.session.as_ref().and_then(|session| {
            session.agent.as_ref().map(|agent| StepAgent {
                name: agent.clone(),
                stands_in_for_a_refused_agent: session.stands_in_for_a_refused_agent,
            })
        });
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.agent_of_the_step = working_agent;
        }
        self.forget_the_provider_outage();
    }

    fn forget_the_provider_outage(&mut self) {
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.provider_outage = None;
        }
    }

    fn forget_the_failed_engagement_unless_a_turn_is_due(&mut self) {
        if !self.turn_is_due() {
            self.engage_an_agent_again();
        }
    }

    fn engage_an_agent_again(&mut self) {
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.failed_engagement = None;
        }
    }

    fn connect_tools(&mut self) {
        if let Some(session) = &mut self.session {
            session.tools_connected = true;
        }
    }

    fn start_turn(&mut self, occurrence: &Occurrence) {
        let next_turn = self.last_turn + 1;
        let step_stands = matches!(self.phase(), Some(StepPhase::Standing { .. }));
        if !step_stands
            || !self.is_written_on_the_current_step(occurrence)
            || occurrence.turn != Some(next_turn)
        {
            return;
        }
        let Some(prompt) = self.visit().map(|visit| self.next_prompt(visit)) else {
            return;
        };
        self.last_turn = next_turn;
        self.answers_to_deliver.clear();
        self.red_commands_of_the_last_quick_check.clear();
        self.messages.send_all_with(next_turn);
        if let Some(stack_state) = &self.stack_state {
            self.stack_states_of_points
                .insert(RestorePoint::BeforeTurn(next_turn), stack_state.clone());
        }
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.notes.clear();
            visit.phase = StepPhase::TurnRunning {
                turn: next_turn,
                started_at: occurrence.time,
                course: TurnCourse::begun_with(prompt),
            };
        }
    }

    fn end_turn(&mut self, occurrence: &Occurrence) {
        let Some(StepPhase::TurnRunning {
            turn,
            started_at,
            course,
        }) = self.phase().cloned()
        else {
            return;
        };
        if occurrence.turn != Some(turn) {
            return;
        }
        self.agent_milliseconds += milliseconds_between(started_at, occurrence.time);
        self.permission_requests.clear();
        self.forget_the_failed_turns();
        if !course.stop_requested && !course.timed_out {
            self.keep_the_step_with_its_working_agent();
        }
        let agent_can_signal = self.agent_can_signal();
        let phase = match course {
            TurnCourse {
                stop_requested: true,
                ..
            } if self.is_leaving_the_step() => {
                self.standstill_after_interruption(Standstill::StoppedByTheHuman)
            }
            TurnCourse {
                stop_requested: true,
                ..
            } => StepPhase::QUIET,
            TurnCourse {
                signal: None,
                timed_out: true,
                ..
            } => self.standstill_after_interruption(Standstill::TurnTimedOut),
            TurnCourse {
                signal,
                timed_out: false,
                ..
            } if self.quick_check_follows(signal.as_ref()) => {
                StepPhase::QuickCheckRunning(QuickCheck {
                    turn,
                    signal_of_the_turn: signal,
                    agent_can_signal,
                    red_commands: Vec::new(),
                })
            }
            TurnCourse { signal, .. } => self.phase_after_turn(signal, agent_can_signal),
        };
        self.move_to(phase);
    }

    fn quick_check_follows(&self, signal: Option<&TurnSignal>) -> bool {
        self.current_step().is_some_and(|step| {
            let gate_follows = signal == Some(&TurnSignal::Ready)
                && !step.gate.is_empty()
                && !self.holds_unsent_messages();
            !step.quick.is_empty() && !gate_follows
        })
    }

    fn phase_after_turn(
        &mut self,
        signal: Option<TurnSignal>,
        agent_can_signal: bool,
    ) -> StepPhase {
        match signal {
            Some(signal) => self.phase_after_signal(signal),
            None => self.standstill_without_ready_signal(agent_can_signal),
        }
    }

    fn interrupt_turn(&mut self, failure: TurnFailure, occurrence: &Occurrence) {
        let (turn, course, running_since) = match self.phase().cloned() {
            Some(StepPhase::TurnRunning {
                turn,
                started_at,
                course,
            }) => (turn, course, Some(started_at)),
            Some(StepPhase::TurnOrphaned { turn, course }) => (turn, course, None),
            _ => return,
        };
        if occurrence.turn != Some(turn) {
            return;
        }
        if let Some(started_at) = running_since {
            self.agent_milliseconds += milliseconds_between(started_at, occurrence.time);
        }
        let failed_agent = self.session.take().and_then(|session| session.agent);
        self.permission_requests.clear();
        let failed_by_itself =
            running_since.is_some() && !course.stop_requested && !course.timed_out;
        if failed_by_itself && failure.of_the_provider.is_none() {
            self.count_the_failed_turn();
        }
        if let (false, Some(signal)) = (course.stop_requested, course.signal) {
            let phase = self.phase_after_signal(signal);
            self.move_to(phase);
            return;
        }
        let cause = if course.stop_requested {
            Standstill::StoppedByTheHuman
        } else if course.timed_out {
            Standstill::TurnTimedOut
        } else if let Some(started_at) = running_since {
            self.standstill_after_a_failure(
                failure,
                failed_agent,
                course.last_tool_call_at.unwrap_or(started_at),
                occurrence.time,
            )
        } else {
            Standstill::Quiet
        };
        let phase = self.standstill_after_interruption(cause);
        self.move_to(phase);
        if let Activity::OnStep(visit) = &mut self.activity {
            visit
                .notes
                .extend(course.prompt.notes_to_repeat_after_an_interruption());
        }
    }

    fn standstill_after_a_failure(
        &mut self,
        failure: TurnFailure,
        failed_agent: Option<String>,
        last_seen_working_at: Timestamp,
        failed_at: Timestamp,
    ) -> Standstill {
        match failure.of_the_provider {
            Some(ProviderFailure::SignInRequired) => Standstill::SignInRequired {
                agent: failed_agent,
                failure: failure.text.cloned(),
            },
            Some(ProviderFailure::ProviderUnavailable) => {
                if let Activity::OnStep(visit) = &mut self.activity {
                    let outage = visit
                        .provider_outage
                        .get_or_insert_with(|| ProviderOutage::begun_at(last_seen_working_at));
                    outage.last_until(failed_at);
                    outage.last_failure = failure.text.cloned();
                    outage.failed_agent = failed_agent.clone();
                    if failure.next_agent.is_some() {
                        outage.refused_agents.extend(failed_agent);
                        return Standstill::Quiet;
                    }
                    if let Some(until) = failure.next_turn_at {
                        outage.begin_a_pause();
                        return Standstill::ProviderPause { until };
                    }
                    outage.wait_for_the_human();
                }
                Standstill::ProviderUnavailable
            }
            None if self.failed_turns_wait_for_the_human() => Standstill::TurnsKeepFailing {
                last_failure: failure.text.cloned(),
            },
            None => Standstill::Quiet,
        }
    }

    fn count_the_failed_turn(&mut self) {
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.failed_turns_in_a_row += 1;
        }
    }

    fn forget_the_failed_turns(&mut self) {
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.failed_turns_in_a_row = 0;
        }
    }

    fn failed_turns_wait_for_the_human(&self) -> bool {
        self.visit().is_some_and(|visit| {
            visit.mode == StepMode::Auto
                && visit.failed_turns_in_a_row >= FAILED_TURNS_BEFORE_THE_HUMAN_IS_ASKED
        })
    }

    fn let_the_turn_time_out(&mut self, occurrence: &Occurrence) {
        if let Some(course) = self.course_of_the_running_turn(occurrence.turn) {
            course.timed_out = true;
        }
    }

    fn request_the_stop_of_turn(&mut self, occurrence: &Occurrence) {
        if let Some(course) = self.course_of_the_running_turn(occurrence.turn) {
            course.stop_requested = true;
        }
    }

    fn accept_ready_signal(&mut self, source: SignalSource, occurrence: &Occurrence) {
        let signalled_turn = match (self.phase(), source) {
            (Some(StepPhase::Standing { .. }), SignalSource::Human) => {
                let phase = self.phase_after_ready_signal();
                self.move_to(phase);
                return;
            }
            (Some(StepPhase::AtAttemptCeiling { .. }), SignalSource::Human) => {
                self.start_the_attempt_the_human_asked_for();
                let phase = self.phase_after_ready_signal();
                self.move_to(phase);
                return;
            }
            (Some(StepPhase::QuickCheckRunning(quick_check)), SignalSource::Human) => {
                let phase = StepPhase::QuickCheckRunning(QuickCheck {
                    signal_of_the_turn: Some(TurnSignal::Ready),
                    ..quick_check.clone()
                });
                self.move_to(phase);
                return;
            }
            (Some(StepPhase::TurnRunning { turn, .. }), SignalSource::Human) => Some(*turn),
            _ => occurrence.turn,
        };
        if let Some(course) = self.course_of_the_running_turn(signalled_turn) {
            course.signal = Some(TurnSignal::Ready);
        }
    }

    fn take_blocked_signal(&mut self, reason: &str, occurrence: &Occurrence) {
        self.see_the_agent_at_work(occurrence);
        if let Some(course) = self.course_of_the_running_turn(occurrence.turn) {
            course.signal = Some(TurnSignal::Blocked {
                reason: reason.to_owned(),
            });
        }
    }

    fn course_of_the_running_turn(&mut self, turn: Option<u64>) -> Option<&mut TurnCourse> {
        let Activity::OnStep(visit) = &mut self.activity else {
            return None;
        };
        match &mut visit.phase {
            StepPhase::TurnRunning {
                turn: running,
                course,
                ..
            } if turn == Some(*running) => Some(course),
            _ => None,
        }
    }

    fn take_question(&mut self, question: AgentQuestion, occurrence: &Occurrence) {
        if self.runs_turn(occurrence.turn) {
            self.see_the_agent_at_work(occurrence);
            self.asked_questions += 1;
            self.questions.push(AskedQuestion {
                asked: self.asked_questions,
                question,
            });
        }
    }

    fn take_permission_request(&mut self, request: PermissionRequest, occurrence: &Occurrence) {
        if self.runs_turn(occurrence.turn) {
            self.permission_requests.push(request);
        }
    }

    fn settle_permission_request(&mut self, request: &str) {
        self.permission_requests
            .retain(|permission_request| permission_request.request != request);
    }

    fn fail_gate_command(&mut self, failed_command: FailedCommand, occurrence: &Occurrence) {
        if self.runs_the_gate_of(occurrence) {
            self.move_to(StepPhase::GateRunning {
                failed_command: Some(failed_command),
            });
        }
    }

    fn finish_gate(&mut self, passed: bool, occurrence: &Occurrence) {
        if !self.runs_the_gate_of(occurrence) {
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
        if passed && self.holds_unsent_messages() {
            self.set_the_end_of_the_step_aside();
        } else if passed {
            let phase = if self.test_count_command.is_some() {
                StepPhase::CountingTests {
                    moment: TestCountMoment::AfterTheGate,
                    test_count: None,
                }
            } else {
                self.phase_at_the_end_of_the_step(None)
            };
            self.move_to(phase);
        } else if attempt >= attempts_allowed {
            self.move_to(StepPhase::AtAttemptCeiling { failed_command });
        } else {
            self.start_next_attempt_after(attempt, failed_command);
        }
    }

    fn finish_step_check(
        &mut self,
        commit: &str,
        protected_files: &[String],
        uncommitted: &[String],
        occurrence: &Occurrence,
    ) {
        if !self.is_written_on_the_current_step(occurrence) {
            return;
        }
        let Some(StepPhase::StepCheckRunning { test_count }) = self.phase().cloned() else {
            return;
        };
        if self.holds_unsent_messages() {
            self.set_the_end_of_the_step_aside();
        } else {
            let step_check = StepCheck {
                commit: Some(commit.to_owned()),
                protected_files: protected_files.to_vec(),
                test_count,
            };
            let phase = self.phase_after_the_files_are_checked_again(step_check, uncommitted);
            self.move_to(phase);
        }
    }

    fn set_the_end_of_the_step_aside(&mut self) {
        self.let_the_green_gate_run_once_more();
        let phase = self.standstill_until_the_messages_are_read();
        self.move_to(phase);
    }

    fn let_the_green_gate_run_once_more(&mut self) {
        let gate_is_skipped = self.checks_the_last_step_before_its_skip();
        if let Activity::OnStep(visit) = &mut self.activity
            && !gate_is_skipped
            && !self.steps[visit.step].gate.is_empty()
        {
            visit.attempt += 1;
            visit.attempts_allowed += 1;
        }
    }

    fn start_the_attempt_the_human_asked_for(&mut self) {
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.attempt += 1;
            visit.attempts_allowed = visit.attempts_allowed.max(visit.attempt);
        }
    }

    fn cancel_gate(&mut self, occurrence: &Occurrence) {
        if !self.runs_the_gate_of(occurrence) {
            return;
        }
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.attempt += 1;
            visit.attempts_allowed += 1;
            visit.phase = StepPhase::QUIET;
        }
    }

    fn fail_quick_check_command(&mut self, red_command: FailedCommand, occurrence: &Occurrence) {
        if !self.runs_the_quick_check_of(occurrence) {
            return;
        }
        if let Activity::OnStep(visit) = &mut self.activity
            && let StepPhase::QuickCheckRunning(quick_check) = &mut visit.phase
        {
            quick_check.red_commands.push(red_command);
        }
    }

    fn finish_quick_check(&mut self, occurrence: &Occurrence) {
        if !self.runs_the_quick_check_of(occurrence) {
            return;
        }
        let Some(StepPhase::QuickCheckRunning(quick_check)) = self.phase().cloned() else {
            return;
        };
        self.red_commands_of_the_last_quick_check = quick_check.red_commands;
        let phase =
            self.phase_after_turn(quick_check.signal_of_the_turn, quick_check.agent_can_signal);
        self.move_to(phase);
    }

    fn cancel_quick_check(&mut self, occurrence: &Occurrence) {
        if !self.runs_the_quick_check_of(occurrence) {
            return;
        }
        let Some(StepPhase::QuickCheckRunning(quick_check)) = self.phase().cloned() else {
            return;
        };
        let phase = match quick_check.signal_of_the_turn {
            Some(TurnSignal::Ready) if !self.holds_unsent_messages() => StepPhase::QUIET,
            Some(signal) => self.phase_after_signal(signal),
            None => StepPhase::QUIET,
        };
        self.move_to(phase);
    }

    fn switch_mode(&mut self, mode: StepMode) {
        let agent_can_signal = self.agent_can_signal();
        let Activity::OnStep(visit) = &mut self.activity else {
            return;
        };
        if visit.mode == mode {
            return;
        }
        visit.mode = mode;
        match mode {
            StepMode::Dialog => {
                if visit.notes.contains(&HarnessNote::Reminder) {
                    visit.notes.retain(|note| note != &HarnessNote::Reminder);
                    visit.reminded = false;
                }
                let waits_for_what_a_dialog_does_not_ask = matches!(
                    visit.phase,
                    StepPhase::Standing {
                        cause: Standstill::NoReadySignal | Standstill::TurnsKeepFailing { .. },
                    }
                );
                if waits_for_what_a_dialog_does_not_ask {
                    visit.phase = StepPhase::QUIET;
                }
                let harness_was_to_repeat_the_turn = match &visit.phase {
                    StepPhase::Standing {
                        cause: Standstill::ProviderPause { .. },
                    } => true,
                    StepPhase::Standing {
                        cause: Standstill::Quiet,
                    } => !visit.notes.is_empty(),
                    _ => false,
                };
                if let Some(outage) = &mut visit.provider_outage
                    && harness_was_to_repeat_the_turn
                {
                    outage.wait_for_the_human();
                    visit.phase = StepPhase::Standing {
                        cause: Standstill::ProviderUnavailable,
                    };
                }
            }
            StepMode::Auto => {
                let waits_to_be_told_to_repeat_the_turn = matches!(
                    visit.phase,
                    StepPhase::Standing {
                        cause: Standstill::ProviderUnavailable,
                    }
                );
                if waits_to_be_told_to_repeat_the_turn {
                    visit.phase = StepPhase::QUIET;
                }
                let nothing_moves_the_step =
                    visit.phase == StepPhase::QUIET && visit.notes.is_empty();
                if nothing_moves_the_step {
                    let phase = self.standstill_without_ready_signal(agent_can_signal);
                    self.move_to(phase);
                }
            }
        }
    }

    fn add_remark(&mut self, remark: Remark) {
        if self.takes_remarks() {
            self.remarks.push(remark);
        }
    }

    fn approve_step(&mut self) {
        if let Some(StepPhase::AwaitingApproval(step_check)) = self.phase().cloned() {
            let phase = self.phase_after_the_consent_of_the_human(step_check);
            self.move_to(phase);
        }
    }

    fn accept_the_findings_of_the_check(&mut self) {
        if let Some(StepPhase::AtGateProtection(step_check)) = self.phase().cloned() {
            let phase = self.phase_after_the_consent_of_the_human(step_check);
            self.move_to(phase);
        }
    }

    fn send_the_findings_of_the_check_back(&mut self) {
        let Some(StepPhase::AtGateProtection(step_check)) = self.phase().cloned() else {
            return;
        };
        let test_count_finding = self.test_count_finding(&step_check);
        self.let_the_green_gate_run_once_more();
        if let Activity::OnStep(visit) = &mut self.activity {
            if !step_check.protected_files.is_empty() {
                visit.notes.push(HarnessNote::ProtectedFilesRejected {
                    files: step_check.protected_files,
                });
            }
            if let Some(finding) = test_count_finding {
                visit.notes.push(HarnessNote::TestCountRejected { finding });
            }
            visit.phase = StepPhase::Standing {
                cause: Standstill::RetryAsked,
            };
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

    fn raise_attention(&mut self, reason: AttentionReason, raised_by: u64) {
        let Some(subject) = self
            .awaited_subjects()
            .into_iter()
            .find(|subject| subject.reason() == reason && !self.attends_to(subject))
        else {
            return;
        };
        self.attentions.push(OpenAttention { raised_by, subject });
    }

    fn resolve_attention(
        &mut self,
        raised_by: u64,
        choice: Option<&str>,
        text: Option<&str>,
        resolved_at: Timestamp,
    ) {
        let Some(position) = self
            .attentions
            .iter()
            .position(|open_attention| open_attention.raised_by == raised_by)
        else {
            return;
        };
        let resolved = self.attentions.remove(position);
        match (resolved.subject, choice) {
            (AttentionSubject::AttemptCeiling, Some(DecisionOption::CONTINUE)) => {
                self.give_more_attempts();
            }
            (AttentionSubject::ReturnCeiling, Some(DecisionOption::CONTINUE)) => {
                self.give_more_returns();
            }
            (AttentionSubject::GateProtection, Some(DecisionOption::ACCEPT)) => {
                self.accept_the_findings_of_the_check();
            }
            (AttentionSubject::GateProtection, Some(DecisionOption::REJECT)) => {
                self.send_the_findings_of_the_check_back();
            }
            (AttentionSubject::BranchNotReady, Some(DecisionOption::ACCEPT)) => {
                self.accept_the_branch_as_it_is();
            }
            (AttentionSubject::BranchNotReady, Some(DecisionOption::REJECT)) => {
                self.reject_the_branch_as_it_is();
            }
            (AttentionSubject::BranchBehind, Some(DecisionOption::REBASE)) => {
                self.synchronize_as_the_human_chose(SyncMethod::Rebase);
            }
            (AttentionSubject::BranchBehind, Some(DecisionOption::MERGE)) => {
                self.synchronize_as_the_human_chose(SyncMethod::Merge);
            }
            (AttentionSubject::BranchBehind, Some(DecisionOption::CONTINUE)) => {
                self.go_on_without_the_sync();
            }
            (AttentionSubject::BaseGateRed, Some(DecisionOption::CONTINUE)) => {
                self.base_gate = BaseGate::Settled;
            }
            (AttentionSubject::BaseGateRed, Some(DecisionOption::RETRY)) => {
                self.base_gate = BaseGate::not_run_yet(
                    &self.base_gate_commands,
                    self.test_count_command.is_some(),
                );
            }
            (AttentionSubject::ConditionUnknown, Some(DecisionOption::CONTINUE)) => {
                self.run_the_step_without_the_answer();
            }
            (AttentionSubject::ConditionUnknown, Some(DecisionOption::RETRY)) => {
                self.check_the_condition_again();
            }
            (AttentionSubject::StackSnapshotFailed, Some(DecisionOption::CONTINUE)) => {
                self.run_the_step_without_a_saved_stack();
            }
            (AttentionSubject::StackSnapshotFailed, Some(DecisionOption::RETRY)) => {
                self.save_the_stack_again();
            }
            (AttentionSubject::RestoreHeld, Some(DecisionOption::RETRY)) => {
                self.repeat_the_held_restore();
            }
            (AttentionSubject::RestoreHeld, Some(DecisionOption::CONTINUE)) => {
                self.go_on_without_saving_the_stack();
            }
            (AttentionSubject::RestoreHeld, Some(DecisionOption::CANCEL)) => {
                self.cancel_the_restore();
            }
            (AttentionSubject::StackRestoreFailed { .. }, Some(DecisionOption::RETRY)) => {
                self.return_the_stack_again();
            }
            (AttentionSubject::StackRestoreFailed { .. }, Some(DecisionOption::CONTINUE)) => {
                self.leave_the_stack_as_it_is();
            }
            (AttentionSubject::CopySetupFailed, Some(DecisionOption::RETRY)) => {
                self.copy = CopyState::Unprepared;
            }
            (AttentionSubject::NoAgentEngaged, Some(DecisionOption::RETRY)) => {
                self.engage_an_agent_again();
            }
            (
                AttentionSubject::TurnTimedOut | AttentionSubject::TurnsKeepFailing,
                Some(DecisionOption::RETRY),
            ) => {
                self.forget_the_failed_turns();
                self.forget_the_provider_outage();
                self.repeat_the_turn_of_a_standing_step();
            }
            (
                AttentionSubject::SignInRequired | AttentionSubject::ProviderUnavailable,
                Some(DecisionOption::RETRY),
            ) => {
                self.forget_the_provider_outage();
                self.repeat_the_turn_of_a_standing_step();
            }
            (
                AttentionSubject::AttemptCeiling
                | AttentionSubject::ReturnCeiling
                | AttentionSubject::CopySetupFailed
                | AttentionSubject::NoAgentEngaged
                | AttentionSubject::TurnTimedOut
                | AttentionSubject::TurnsKeepFailing
                | AttentionSubject::SignInRequired
                | AttentionSubject::ProviderUnavailable
                | AttentionSubject::GateProtection
                | AttentionSubject::BaseGateRed
                | AttentionSubject::ConditionUnknown
                | AttentionSubject::StackSnapshotFailed
                | AttentionSubject::StackRestoreFailed { .. }
                | AttentionSubject::BranchNotReady
                | AttentionSubject::BranchBehind,
                Some(DecisionOption::ABANDON),
            ) => {
                self.agent_milliseconds = self.agent_milliseconds_until(resolved_at);
                self.activity = Activity::Closing {
                    outcome: TaskOutcome::Abandoned,
                };
            }
            (AttentionSubject::AgentQuestion { asked }, _) => {
                self.take_answer(asked, choice, text);
            }
            _ => {}
        }
    }

    fn repeat_the_turn_of_a_standing_step(&mut self) {
        if matches!(self.phase(), Some(StepPhase::Standing { .. })) {
            self.move_to(StepPhase::Standing {
                cause: Standstill::RetryAsked,
            });
        }
    }

    fn give_more_attempts(&mut self) {
        let Some(visit) = self.visit().cloned() else {
            return;
        };
        let StepPhase::AtAttemptCeiling { failed_command } = &visit.phase else {
            return;
        };
        let attempts_allowed = visit.attempt + self.attempts_the_human_can_add(&visit);
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.attempts_allowed = attempts_allowed;
        }
        self.start_next_attempt_after(visit.attempt, failed_command.clone());
    }

    fn attempts_the_human_can_add(&self, visit: &StepVisit) -> u64 {
        match visit.attempts_allowed.saturating_sub(visit.attempt) {
            0 => u64::from(self.steps[visit.step].max_attempts).max(1),
            attempts_allowed_by_a_changed_plan => attempts_allowed_by_a_changed_plan,
        }
    }

    fn give_more_returns(&mut self) {
        let Some(visit) = self.visit_in(|phase| matches!(phase, StepPhase::AtReturnCeiling)) else {
            return;
        };
        let step = &self.steps[visit.step];
        let more_returns = u64::from(step.max_returns.unwrap_or(0)).max(1);
        *self
            .extra_returns_by_rejecting_step
            .entry(step.id.clone())
            .or_default() += more_returns;
        self.move_to(StepPhase::Returning);
    }

    fn take_answer(&mut self, asked: u64, choice: Option<&str>, text: Option<&str>) {
        let Some(position) = self
            .questions
            .iter()
            .position(|asked_question| asked_question.asked == asked)
        else {
            return;
        };
        let answered = self.questions.remove(position).question;
        let answer = match (text, choice) {
            (Some(text), _) => Some(text.to_owned()),
            (None, Some(choice)) => answered.option_text(choice),
            (None, None) => None,
        };
        if let Some(answer) = answer {
            self.answers_to_deliver.push(QuestionAnswer {
                question: answered.question,
                answer,
            });
        }
    }

    fn start_next_attempt_after(
        &mut self,
        failed_attempt: u64,
        failed_command: Option<FailedCommand>,
    ) {
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.attempt = failed_attempt + 1;
            visit
                .notes
                .retain(|note| !matches!(note, HarnessNote::GateFailure { .. }));
            visit.notes.push(HarnessNote::GateFailure {
                attempt: failed_attempt,
                failed_command,
            });
            visit.phase = StepPhase::QUIET;
        }
    }

    fn phase_after_signal(&mut self, signal: TurnSignal) -> StepPhase {
        match signal {
            TurnSignal::Ready => self.phase_after_ready_signal(),
            TurnSignal::Blocked { reason } => StepPhase::Standing {
                cause: Standstill::Blocked { reason },
            },
        }
    }

    fn phase_after_ready_signal(&mut self) -> StepPhase {
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.reminded = false;
            visit.approval_in_force = None;
        }
        self.give_up_the_branch_check_after_the_gate();
        self.forget_the_provider_outage();
        if self.holds_unsent_messages() {
            return self.standstill_until_the_messages_are_read();
        }
        if self.needs_the_branch_check() {
            StepPhase::BranchCheckRunning {
                sync: SyncAfterCheck::AsDecided,
            }
        } else {
            self.phase_with_a_ready_branch()
        }
    }

    fn standstill_until_the_messages_are_read(&mut self) -> StepPhase {
        if let Activity::OnStep(visit) = &mut self.activity
            && visit.leave.is_none()
            && !visit.notes.contains(&HarnessNote::ReadySignalDropped)
        {
            visit.notes.push(HarnessNote::ReadySignalDropped);
        }
        StepPhase::QUIET
    }

    fn phase_at_the_end_of_the_step(&mut self, test_count: Option<TestCount>) -> StepPhase {
        if self.owes_the_branch_check_after_the_gate() {
            return self.phase_with_the_end_of_the_step_checked_again(test_count);
        }
        self.set_the_branch_check_after_the_gate(None);
        let nothing_to_check =
            self.protected_paths.is_empty() && self.branch_the_step_has_to_leave_ready().is_none();
        if nothing_to_check {
            self.phase_after_step_check(StepCheck {
                test_count,
                ..StepCheck::default()
            })
        } else {
            StepPhase::StepCheckRunning { test_count }
        }
    }

    fn phase_after_step_check(&self, step_check: StepCheck) -> StepPhase {
        let human_approves_the_step = !self.checks_the_last_step_before_its_skip()
            && self
                .current_step()
                .is_some_and(|step| step.approval.is_some());
        let approval_is_in_force = self
            .visit()
            .is_some_and(|visit| visit.approval_in_force.is_some());
        let needs_the_human = !step_check.protected_files.is_empty()
            || self.test_count_finding(&step_check).is_some();
        if approval_is_in_force && !needs_the_human {
            StepPhase::Passing(step_check)
        } else if human_approves_the_step {
            StepPhase::AwaitingApproval(step_check)
        } else if needs_the_human {
            StepPhase::AtGateProtection(step_check)
        } else {
            StepPhase::Passing(step_check)
        }
    }

    fn test_count_finding(&self, step_check: &StepCheck) -> Option<TestCountFinding> {
        self.known_test_count
            .finding_about(step_check.test_count.as_ref()?)
    }

    fn agent_can_signal(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.tools_connected)
    }

    fn standstill_without_ready_signal(&mut self, agent_can_signal: bool) -> StepPhase {
        let next_turn_belongs_to_the_human =
            !self.questions.is_empty() || self.holds_words_of_the_human();
        match &mut self.activity {
            Activity::OnStep(visit)
                if visit.mode == StepMode::Dialog || next_turn_belongs_to_the_human =>
            {
                StepPhase::QUIET
            }
            Activity::OnStep(visit) if agent_can_signal && !visit.reminded => {
                visit.reminded = true;
                visit.notes.push(HarnessNote::Reminder);
                StepPhase::QUIET
            }
            _ => StepPhase::Standing {
                cause: Standstill::NoReadySignal,
            },
        }
    }

    fn standstill_after_interruption(&mut self, cause: Standstill) -> StepPhase {
        let task_title = self.title.clone();
        if let Activity::OnStep(visit) = &mut self.activity {
            visit.notes.push(HarnessNote::Interruption {
                task_title,
                instruction: self.steps[visit.step].instruction.clone(),
            });
        }
        StepPhase::Standing { cause }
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

    fn awaited_subjects(&self) -> Vec<AttentionSubject> {
        if !self.is_open() {
            return Vec::new();
        }
        let mut awaited = Vec::new();
        if matches!(self.copy, CopyState::SetupFailed { .. }) {
            awaited.push(AttentionSubject::CopySetupFailed);
        }
        if matches!(self.base_gate, BaseGate::Red { .. }) {
            awaited.push(AttentionSubject::BaseGateRed);
        }
        if self.restore_waits_for_the_human() {
            awaited.push(AttentionSubject::RestoreHeld);
        }
        if let Some(UnreturnedStack { stack_return, .. }) = &self.unreturned_stack {
            awaited.push(AttentionSubject::StackRestoreFailed {
                restore: stack_return.number,
            });
        }
        if self.is_asked_to_leave_the_step_at_once() {
            return awaited;
        }
        if self.failed_engagement().is_some() {
            awaited.push(AttentionSubject::NoAgentEngaged);
        }
        awaited.extend(self.subject_of_the_phase());
        if self.lasting_outage_is_shown() {
            awaited.push(AttentionSubject::ProviderUnavailable);
        }
        awaited.extend(self.questions.iter().map(|asked_question| {
            AttentionSubject::AgentQuestion {
                asked: asked_question.asked,
            }
        }));
        awaited.extend(self.permission_requests.iter().map(|permission_request| {
            AttentionSubject::Permission {
                request: permission_request.request.clone(),
            }
        }));
        awaited
    }

    fn subject_of_the_phase(&self) -> Option<AttentionSubject> {
        let subject = self.phase()?.awaited_subject()?;
        let settled_by_the_words_of_the_human = matches!(
            subject,
            AttentionSubject::TurnTimedOut
                | AttentionSubject::TurnsKeepFailing
                | AttentionSubject::SignInRequired
        ) && self.turn_is_due();
        (!settled_by_the_words_of_the_human).then_some(subject)
    }

    fn lasting_outage_is_shown(&self) -> bool {
        let Some(visit) = self.visit() else {
            return false;
        };
        let needs_the_human = visit
            .provider_outage
            .as_ref()
            .is_some_and(|outage| outage.needs_the_human);
        let step_waits_for_the_provider = match &visit.phase {
            StepPhase::TurnRunning { .. }
            | StepPhase::TurnOrphaned { .. }
            | StepPhase::Standing {
                cause: Standstill::ProviderPause { .. } | Standstill::ProviderUnavailable,
            } => true,
            _ => self.turn_is_due(),
        };
        needs_the_human && step_waits_for_the_provider && visit.failed_engagement.is_none()
    }

    fn attends_to(&self, subject: &AttentionSubject) -> bool {
        self.attentions
            .iter()
            .any(|open_attention| &open_attention.subject == subject)
    }

    fn matter_of(&self, subject: &AttentionSubject) -> Option<AttentionMatter> {
        Some(match subject {
            AttentionSubject::StepApproval => {
                let StepPhase::AwaitingApproval(step_check) = self.phase()? else {
                    return None;
                };
                let test_count_finding = self.test_count_finding(step_check);
                AttentionMatter::StepApproval {
                    decision_point: DecisionPoint::step_approval(
                        self.current_step()?,
                        &step_check.protected_files,
                        test_count_finding.as_ref(),
                    ),
                    failed_count: test_count_finding.and_then(TestCountFinding::failed_count),
                }
            }
            AttentionSubject::GateProtection => {
                let StepPhase::AtGateProtection(step_check) = self.phase()? else {
                    return None;
                };
                let step = self.current_step()?;
                let protected_files = &step_check.protected_files;
                let test_count_finding = self.test_count_finding(step_check);
                AttentionMatter::GateProtection {
                    decision_point: if self.checks_the_last_step_before_its_skip() {
                        DecisionPoint::protected_files_before_a_skip(step, protected_files)
                    } else {
                        DecisionPoint::gate_protection(
                            step,
                            protected_files,
                            test_count_finding.as_ref(),
                        )
                    },
                    failed_count: test_count_finding.and_then(TestCountFinding::failed_count),
                }
            }
            AttentionSubject::BranchNotReady => {
                let visit = self.visit()?;
                let StepPhase::AtBranchNotReady { obstacle, .. } = &visit.phase else {
                    return None;
                };
                let step = &self.steps[visit.step];
                AttentionMatter::BranchNotReady {
                    decision_point: if self.checks_the_last_step_before_its_skip() {
                        DecisionPoint::branch_not_ready_before_a_skip(step, obstacle)
                    } else {
                        DecisionPoint::branch_not_ready(
                            step,
                            obstacle,
                            visit.branch_returns.used_up(),
                        )
                    },
                    output_of_the_sync: match obstacle {
                        BranchObstacle::NotReady(_) => None,
                        BranchObstacle::NotSynchronized(failed_sync) => failed_sync.output.clone(),
                    },
                }
            }
            AttentionSubject::BranchBehind => {
                let StepPhase::AtBranchBehind { lag } = self.phase()? else {
                    return None;
                };
                AttentionMatter::BranchBehind(DecisionPoint::branch_behind(
                    self.current_step()?,
                    self.branch.as_deref()?,
                    lag,
                ))
            }
            AttentionSubject::BaseGateRed => {
                let BaseGate::Red {
                    red_commands,
                    failed_count,
                } = &self.base_gate
                else {
                    return None;
                };
                AttentionMatter::BaseGateRed {
                    decision_point: DecisionPoint::base_gate_red(
                        red_commands,
                        failed_count.as_ref(),
                    ),
                    red_commands: red_commands.clone(),
                    failed_count: failed_count.clone(),
                }
            }
            AttentionSubject::ConditionUnknown => {
                let StepPhase::AtUnknownCondition { broken_command } = self.phase()? else {
                    return None;
                };
                AttentionMatter::ConditionUnknown {
                    decision_point: DecisionPoint::condition_unknown(
                        self.current_step()?,
                        broken_command.as_ref(),
                    ),
                    output: broken_command
                        .as_ref()
                        .and_then(|broken_command| broken_command.output.clone()),
                }
            }
            AttentionSubject::StackSnapshotFailed => {
                let StepPhase::AtFailedStackSnapshot { failure, .. } = self.phase()? else {
                    return None;
                };
                AttentionMatter::StackSnapshotFailed {
                    decision_point: DecisionPoint::stack_snapshot_failed(
                        self.current_step()?,
                        failure,
                    ),
                    output: failure.output(),
                }
            }
            AttentionSubject::RestoreHeld => self.matter_of_the_held_restore()?,
            AttentionSubject::StackRestoreFailed { .. } => self.matter_of_the_unreturned_stack()?,
            AttentionSubject::AttemptCeiling => {
                let visit = self.visit()?;
                let StepPhase::AtAttemptCeiling { failed_command } = &visit.phase else {
                    return None;
                };
                AttentionMatter::AttemptCeiling {
                    decision_point: DecisionPoint::attempt_ceiling(
                        &self.steps[visit.step].id,
                        visit.attempt,
                        self.attempts_the_human_can_add(visit),
                        failed_command.as_ref().map(FailedCommand::failure),
                    ),
                    output: failed_command
                        .as_ref()
                        .and_then(|failed_command| failed_command.output.clone()),
                }
            }
            AttentionSubject::ReturnCeiling => {
                AttentionMatter::ReturnCeiling(DecisionPoint::return_ceiling(self.current_step()?))
            }
            AttentionSubject::NoReadySignal => AttentionMatter::NoReadySignal,
            AttentionSubject::TurnTimedOut => AttentionMatter::TurnTimedOut,
            AttentionSubject::TurnsKeepFailing => {
                let visit = self.visit()?;
                let StepPhase::Standing {
                    cause: Standstill::TurnsKeepFailing { last_failure },
                } = &visit.phase
                else {
                    return None;
                };
                AttentionMatter::TurnsKeepFailing {
                    failed_turns_in_a_row: visit.failed_turns_in_a_row,
                    last_failure: last_failure.clone(),
                }
            }
            AttentionSubject::SignInRequired => {
                let StepPhase::Standing {
                    cause: Standstill::SignInRequired { agent, failure },
                } = self.phase()?
                else {
                    return None;
                };
                AttentionMatter::SignInRequired {
                    agent: agent.clone(),
                    failure: failure.clone(),
                }
            }
            AttentionSubject::ProviderUnavailable => {
                let visit = self.visit()?;
                let outage = visit.provider_outage.as_ref()?;
                let next_turn_at = match visit.phase {
                    StepPhase::Standing {
                        cause: Standstill::ProviderPause { until },
                    } => Some(until),
                    _ => None,
                };
                AttentionMatter::ProviderUnavailable {
                    agent: outage.failed_agent.clone(),
                    began_at: outage.began_at,
                    next_turn_at,
                    last_failure: outage.last_failure.clone(),
                }
            }
            AttentionSubject::Blocked => {
                let StepPhase::Standing {
                    cause: Standstill::Blocked { reason },
                } = self.phase()?
                else {
                    return None;
                };
                AttentionMatter::Blocked {
                    reason: reason.clone(),
                }
            }
            AttentionSubject::CopySetupFailed => {
                let CopyState::SetupFailed {
                    exit_code,
                    timed_out,
                    output,
                } = &self.copy
                else {
                    return None;
                };
                AttentionMatter::CopySetupFailed {
                    exit_code: *exit_code,
                    timed_out: *timed_out,
                    output: output.clone(),
                }
            }
            AttentionSubject::NoAgentEngaged => {
                let FailedEngagement { reason, rejections } = self.failed_engagement()?;
                AttentionMatter::NoAgentEngaged {
                    reason: reason.clone(),
                    rejections: rejections.clone(),
                }
            }
            AttentionSubject::AgentQuestion { asked } => AttentionMatter::AgentQuestion(
                self.asked_question(*asked)?.question.decision_point(),
            ),
            AttentionSubject::Permission { request } => {
                AttentionMatter::PermissionRequest(self.permission_request(request)?.clone())
            }
        })
    }

    fn next_consequence(&self, time: Timestamp, start_of_work: StartOfWork) -> Option<Occurrence> {
        self.resolution_of_settled_attention(time)
            .or_else(|| self.delivery_of_sent_message(time))
            .or_else(|| self.removal_of_message_the_closed_task_never_sent(time))
            .or_else(|| self.stop_for_message_to_deliver_now(time, start_of_work))
            .or_else(|| self.next_move_of_the_cycle(time, start_of_work))
            .or_else(|| self.raising_of_awaited_attention(time))
    }

    fn resolution_of_settled_attention(&self, time: Timestamp) -> Option<Occurrence> {
        let awaited = self.awaited_subjects();
        let settled = self
            .attentions
            .iter()
            .find(|open_attention| !awaited.contains(&open_attention.subject))?;
        Some(self.occurrence_on_current_step(
            time,
            EventKind::AttentionResolved {
                raised: settled.raised_by,
                choice: None,
                text: None,
            },
        ))
    }

    fn delivery_of_sent_message(&self, time: Timestamp) -> Option<Occurrence> {
        let sent = self.messages.first_sent()?;
        let mut occurrence = self.occurrence_on_current_step(
            time,
            EventKind::MessageDelivered {
                message: sent.number,
            },
        );
        occurrence.turn = sent.sent_with_turn;
        Some(occurrence)
    }

    fn removal_of_message_the_closed_task_never_sent(&self, time: Timestamp) -> Option<Occurrence> {
        if !matches!(self.activity, Activity::Closed { .. }) {
            return None;
        }
        let never_sent = self.messages.unsent().next()?;
        Some(self.occurrence(
            time,
            EventKind::MessageRemoved {
                message: never_sent.number,
            },
        ))
    }

    fn stop_for_message_to_deliver_now(
        &self,
        time: Timestamp,
        start_of_work: StartOfWork,
    ) -> Option<Occurrence> {
        if self.new_work_waits(start_of_work) {
            return None;
        }
        match self.phase()? {
            StepPhase::TurnRunning {
                turn,
                course:
                    TurnCourse {
                        stop_requested: false,
                        ..
                    },
                ..
            } if self.messages.holds_unsent_for_now() => {
                Some(self.occurrence_of_turn(time, *turn, EventKind::TurnStopped))
            }
            StepPhase::QuickCheckRunning(quick_check) if self.messages.holds_unsent_for_now() => {
                Some(self.cancellation_of_quick_check(time, quick_check.turn))
            }
            _ => None,
        }
    }

    fn next_move_of_the_cycle(
        &self,
        time: Timestamp,
        start_of_work: StartOfWork,
    ) -> Option<Occurrence> {
        match &self.activity {
            Activity::Entering { step, .. } => {
                Some(self.occurrence_on_step(time, *step, EventKind::StepEntered))
            }
            Activity::OnStep(_) if self.holds_the_step_for_a_restore() => {
                self.next_move_of_the_restore(time)
            }
            Activity::OnStep(_) if self.is_kept_from_passing_its_last_step(start_of_work) => None,
            Activity::OnStep(visit) => self
                .next_move_of_the_leave(time)
                .or_else(|| self.next_move_of_the_step(visit, time)),
            Activity::Closing {
                outcome: TaskOutcome::Done,
            } if self.closing_waits(start_of_work) => None,
            Activity::Closing { outcome } => {
                Some(self.occurrence(time, self.closing_event(*outcome, time)))
            }
            Activity::Closed { .. } => None,
        }
    }

    fn next_move_of_the_step(&self, visit: &StepVisit, time: Timestamp) -> Option<Occurrence> {
        match &visit.phase {
            StepPhase::TurnOrphaned { turn, .. } => Some(self.occurrence_of_turn(
                time,
                *turn,
                self.interruption_of_turn(*turn, None, Vec::new(), time),
            )),
            StepPhase::Standing {
                cause: Standstill::ProviderPause { until },
            } if *until <= time => {
                Some(self.occurrence_on_current_step(time, EventKind::ProviderPauseEnded))
            }
            StepPhase::Passing(_) => {
                Some(self.occurrence_on_current_step(time, EventKind::StepPassed))
            }
            StepPhase::Returning => Some(self.occurrence_on_current_step(
                time,
                EventKind::StepReturned {
                    to: self.steps[visit.step].return_step.clone(),
                },
            )),
            _ => None,
        }
    }

    fn raising_of_awaited_attention(&self, time: Timestamp) -> Option<Occurrence> {
        let unattended = self
            .awaited_subjects()
            .into_iter()
            .find(|subject| !self.attends_to(subject))?;
        Some(self.occurrence_on_current_step(
            time,
            EventKind::AttentionRaised {
                reason: unattended.reason(),
            },
        ))
    }

    fn closing_event(&self, outcome: TaskOutcome, closed_at: Timestamp) -> EventKind {
        EventKind::TaskClosed {
            outcome,
            steps: self.passed_steps,
            returns: self.returns,
            agent_milliseconds: self.agent_milliseconds_until(closed_at),
            human_wait_milliseconds: self.human_wait_milliseconds_until(closed_at),
        }
    }

    fn first_occurrence_of(
        &self,
        command: TaskCommand,
        time: Timestamp,
    ) -> Result<Option<Occurrence>, TaskCommandRefusal> {
        if self.holds_the_step_for_a_restore() && command.waits_for_the_end_of_a_restore() {
            return Err(TaskCommandRefusal::RestoreIsNotOver { task: self.number });
        }
        Ok(Some(match command {
            TaskCommand::RecordCopyScript {
                script,
                exit_code,
                timed_out,
            } => self.occurrence(
                time,
                EventKind::CopyScriptFinished {
                    script,
                    exit_code,
                    timed_out,
                },
            ),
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
            TaskCommand::RecordEngagementFailed { role, reason } => {
                let next_turn_at = self
                    .lacks_a_stand_in(&role)
                    .then(|| self.end_of_the_next_pause(time));
                let mut occurrence = self.occurrence_on_current_step(
                    time,
                    EventKind::EngagementFailed {
                        reason,
                        next_turn_at,
                    },
                );
                occurrence.role = Some(role);
                occurrence
            }
            TaskCommand::RecordToolsConnected => self.occurrence(time, EventKind::ToolsConnected),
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
            TaskCommand::RecordTurnTimedOut { turn } => {
                self.occurrence_of_turn(time, turn, EventKind::TurnTimedOut)
            }
            TaskCommand::RecordTurnInterrupted {
                turn,
                provider_failure,
                candidates,
            } => self.occurrence_of_turn(
                time,
                turn,
                self.interruption_of_turn(turn, provider_failure, candidates, time),
            ),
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
                self.refuse_while_messages_wait()?;
                self.occurrence_on_current_step(
                    time,
                    EventKind::ReadySignalled {
                        source: SignalSource::Human,
                    },
                )
            }
            TaskCommand::AskHuman { turn, question } => self.occurrence_of_turn(
                time,
                turn,
                EventKind::ToolAsk {
                    question: question.question,
                    options: question.options,
                    recommended: question.recommended,
                    rationale: question.rationale,
                },
            ),
            TaskCommand::ReportBlocked { turn, reason } => {
                self.occurrence_of_turn(time, turn, EventKind::ToolBlocked { reason })
            }
            TaskCommand::RequestPermission { turn, request } => self.occurrence_of_turn(
                time,
                turn,
                EventKind::PermissionRequested {
                    request: request.request,
                    description: request.description,
                    options: request.options,
                },
            ),
            TaskCommand::RecordGateCommand {
                attempt,
                command,
                exit_code,
                timed_out,
                duration_milliseconds,
            } => {
                let mut occurrence = self.occurrence_of_gate_attempt(
                    time,
                    attempt,
                    EventKind::GateCommandFinished {
                        command,
                        exit_code,
                        timed_out,
                    },
                );
                occurrence.duration_milliseconds = Some(duration_milliseconds);
                occurrence
            }
            TaskCommand::RecordGateFinished { attempt, passed } => {
                self.occurrence_of_gate_attempt(time, attempt, EventKind::GateFinished { passed })
            }
            TaskCommand::RecordBaseGateCommand {
                command,
                exit_code,
                timed_out,
                duration_milliseconds,
            } => Occurrence {
                duration_milliseconds: Some(duration_milliseconds),
                ..self.occurrence_on_current_step(
                    time,
                    EventKind::CheckCommandFinished {
                        check: CheckKind::BaseGate,
                        command,
                        exit_code,
                        timed_out,
                        tests: None,
                    },
                )
            },
            TaskCommand::RecordBaseGateFinished { passed } => self.occurrence_on_current_step(
                time,
                EventKind::CheckFinished {
                    check: CheckKind::BaseGate,
                    passed,
                },
            ),
            TaskCommand::RecordConditionCommand {
                command,
                exit_code,
                timed_out,
                duration_milliseconds,
            } => Occurrence {
                duration_milliseconds: Some(duration_milliseconds),
                ..self.occurrence_of_condition(
                    time,
                    EventKind::CheckCommandFinished {
                        check: CheckKind::Condition,
                        command,
                        exit_code,
                        timed_out,
                        tests: None,
                    },
                )
            },
            TaskCommand::RecordConditionFinished { passed } => self.occurrence_of_condition(
                time,
                EventKind::CheckFinished {
                    check: CheckKind::Condition,
                    passed,
                },
            ),
            TaskCommand::RecordStackSnapshotCommand {
                command,
                exit_code,
                timed_out,
                duration_milliseconds,
            } => Occurrence {
                duration_milliseconds: Some(duration_milliseconds),
                ..self.occurrence_of_stack_snapshot(
                    time,
                    EventKind::CheckCommandFinished {
                        check: CheckKind::StackSnapshot,
                        command,
                        exit_code,
                        timed_out,
                        tests: None,
                    },
                )
            },
            TaskCommand::RecordStackSnapshotFinished { passed } => self
                .occurrence_of_stack_snapshot(
                    time,
                    EventKind::CheckFinished {
                        check: CheckKind::StackSnapshot,
                        passed,
                    },
                ),
            TaskCommand::RequestRestore { to } => self.request_for_the_restore(to, time)?,
            TaskCommand::RecordFilesNotReturned => self.occurrence_on_current_step(
                time,
                EventKind::AttentionRaised {
                    reason: AttentionReason::RestoreHeld,
                },
            ),
            TaskCommand::RecordStackRestoreCommand {
                command,
                exit_code,
                timed_out,
                duration_milliseconds,
            } => Occurrence {
                duration_milliseconds: Some(duration_milliseconds),
                ..self.occurrence_of_stack_restore(
                    time,
                    EventKind::CheckCommandFinished {
                        check: CheckKind::StackRestore,
                        command,
                        exit_code,
                        timed_out,
                        tests: None,
                    },
                )
            },
            TaskCommand::RecordStackRestoreFinished { passed } => self.occurrence_of_stack_restore(
                time,
                EventKind::CheckFinished {
                    check: CheckKind::StackRestore,
                    passed,
                },
            ),
            TaskCommand::RecordQuickCheckCommand {
                turn,
                command,
                exit_code,
                timed_out,
                duration_milliseconds,
            } => {
                let mut occurrence = self.occurrence_of_quick_check(
                    time,
                    turn,
                    EventKind::CheckCommandFinished {
                        check: CheckKind::Quick,
                        command,
                        exit_code,
                        timed_out,
                        tests: None,
                    },
                );
                occurrence.duration_milliseconds = Some(duration_milliseconds);
                occurrence
            }
            TaskCommand::RecordQuickCheckFinished { turn, passed } => self
                .occurrence_of_quick_check(
                    time,
                    turn,
                    EventKind::CheckFinished {
                        check: CheckKind::Quick,
                        passed,
                    },
                ),
            TaskCommand::RecordTestCountCommand {
                command,
                exit_code,
                timed_out,
                duration_milliseconds,
                tests,
            } => Occurrence {
                duration_milliseconds: Some(duration_milliseconds),
                ..self.occurrence_on_current_step(
                    time,
                    EventKind::CheckCommandFinished {
                        check: CheckKind::TestCount,
                        command,
                        exit_code,
                        timed_out,
                        tests,
                    },
                )
            },
            TaskCommand::RecordTestCountFinished { passed } => self.occurrence_on_current_step(
                time,
                EventKind::CheckFinished {
                    check: CheckKind::TestCount,
                    passed,
                },
            ),
            TaskCommand::RecordBranchCheck(checked_branch) => {
                let branch_checked = EventKind::BranchChecked(checked_branch);
                if self.runs_the_branch_check() {
                    self.occurrence_on_current_step(time, branch_checked)
                } else {
                    self.occurrence(time, branch_checked)
                }
            }
            TaskCommand::RecordBranchSync(finished_sync) => {
                let branch_sync_finished = EventKind::BranchSyncFinished(finished_sync);
                if self.runs_the_branch_sync() {
                    self.occurrence_on_current_step(time, branch_sync_finished)
                } else {
                    self.occurrence(time, branch_sync_finished)
                }
            }
            TaskCommand::RecordStepCheck {
                commit,
                protected_files,
                uncommitted,
            } => {
                let step_checked = EventKind::StepChecked {
                    commit,
                    protected_files,
                    uncommitted,
                };
                if self.runs_the_step_check() {
                    self.occurrence_on_current_step(time, step_checked)
                } else {
                    self.occurrence(time, step_checked)
                }
            }
            TaskCommand::AddRemark(remark) => {
                if !self.takes_remarks() {
                    return Err(TaskCommandRefusal::NoStepUnderReview { task: self.number });
                }
                self.occurrence_on_current_step(time, EventKind::RemarkAdded(remark.into()))
            }
            TaskCommand::ApproveStep => {
                self.refuse_unless_under_review()?;
                self.refuse_while_messages_wait()?;
                self.occurrence_on_current_step(time, EventKind::StepApproved)
            }
            TaskCommand::RejectStep => {
                self.refuse_unless_under_review()?;
                self.occurrence_on_current_step(time, EventKind::StepRejected)
            }
            TaskCommand::AnswerAttention { attention, answer } => {
                self.refuse_when_closed()?;
                let Some(open_attention) = self
                    .attentions
                    .iter()
                    .find(|open_attention| open_attention.raised_by == attention)
                else {
                    return Err(TaskCommandRefusal::NoSuchAttention {
                        task: self.number,
                        attention,
                    });
                };
                let answering_event = self.event_of_answer(open_attention, answer)?;
                self.occurrence_on_current_step(time, answering_event)
            }
            TaskCommand::QueueMessage { delivery } => {
                self.refuse_when_closed()?;
                self.occurrence_on_current_step(time, EventKind::MessageQueued { delivery })
            }
            TaskCommand::EditMessage { message } => {
                self.refuse_unless_queued(message)?;
                self.occurrence_on_current_step(time, EventKind::MessageEdited { message })
            }
            TaskCommand::RemoveMessage { message } => {
                self.refuse_unless_queued(message)?;
                self.occurrence_on_current_step(time, EventKind::MessageRemoved { message })
            }
            TaskCommand::SwitchMode { mode } => {
                self.refuse_when_closed()?;
                self.occurrence_on_current_step(time, EventKind::ModeSwitched { mode })
            }
            TaskCommand::Stop => {
                self.refuse_when_closed()?;
                self.cancellation_of_the_present_work(time)
                    .ok_or(TaskCommandRefusal::NothingToStop { task: self.number })?
            }
            TaskCommand::LeaveStep(leave) => self.request_for_the_leave(leave, time)?,
            TaskCommand::ChangeSteps(plan) => return self.change_of_steps(plan, time),
            TaskCommand::Pause => self.request_for_the_pause(time)?,
            TaskCommand::Resume => self.request_for_the_end_of_the_pause(time)?,
            TaskCommand::Abandon => {
                if matches!(self.activity, Activity::Closed { .. }) {
                    return Err(TaskCommandRefusal::TaskClosed { task: self.number });
                }
                self.occurrence(time, self.closing_event(TaskOutcome::Abandoned, time))
            }
        }))
    }

    fn cancellation_of_the_present_work(&self, time: Timestamp) -> Option<Occurrence> {
        if self.holds_the_step_for_a_restore() {
            return self.cancellation_of_the_restore(time);
        }
        self.cancellation_of_the_work_before_the_first_turn(time)
            .or_else(|| self.cancellation_of_the_work_of_the_step(time))
    }

    fn cancellation_of_the_work_before_the_first_turn(
        &self,
        time: Timestamp,
    ) -> Option<Occurrence> {
        let check = if self.runs_the_base_gate() {
            CheckKind::BaseGate
        } else if self.counts_the_tests_before_the_work() {
            CheckKind::TestCount
        } else {
            return None;
        };
        Some(self.occurrence_on_current_step(time, EventKind::CheckCancelled { check }))
    }

    fn cancellation_of_the_work_of_the_step(&self, time: Timestamp) -> Option<Occurrence> {
        let visit = self.visit()?;
        Some(match &visit.phase {
            StepPhase::ConditionRunning { .. } if self.runs_the_condition() => self
                .occurrence_on_current_step(
                    time,
                    EventKind::CheckCancelled {
                        check: CheckKind::Condition,
                    },
                ),
            StepPhase::StackSnapshotRunning { .. } if self.runs_the_stack_snapshot() => self
                .occurrence_on_current_step(
                    time,
                    EventKind::CheckCancelled {
                        check: CheckKind::StackSnapshot,
                    },
                ),
            StepPhase::TurnRunning { turn, .. } => {
                self.occurrence_of_turn(time, *turn, EventKind::TurnStopped)
            }
            StepPhase::GateRunning { .. } => {
                self.occurrence_of_gate_attempt(time, visit.attempt, EventKind::GateCancelled)
            }
            StepPhase::QuickCheckRunning(quick_check) => {
                self.cancellation_of_quick_check(time, quick_check.turn)
            }
            StepPhase::CountingTests { .. } => self.occurrence_on_current_step(
                time,
                EventKind::CheckCancelled {
                    check: CheckKind::TestCount,
                },
            ),
            StepPhase::BranchSyncRunning { .. } => {
                self.occurrence_on_current_step(time, EventKind::BranchSyncCancelled)
            }
            _ => return None,
        })
    }

    fn interruption_of_turn(
        &self,
        turn: u64,
        failure: Option<ProviderFailure>,
        candidates: Vec<String>,
        time: Timestamp,
    ) -> EventKind {
        let harness_repeats_the_turn = failure == Some(ProviderFailure::ProviderUnavailable)
            && self.visit().is_some_and(|visit| {
                visit.mode == StepMode::Auto
                    && matches!(
                        &visit.phase,
                        StepPhase::TurnRunning { turn: running, course, .. }
                            if *running == turn && course.goes_on_undisturbed()
                    )
            });
        if !harness_repeats_the_turn {
            return EventKind::TurnInterrupted {
                failure,
                next_agent: None,
                next_turn_at: None,
            };
        }
        let next_agent = self.first_not_refused_of(candidates);
        let next_turn_at = next_agent
            .is_none()
            .then(|| self.end_of_the_next_pause(time));
        EventKind::TurnInterrupted {
            failure,
            next_agent,
            next_turn_at,
        }
    }

    fn first_not_refused_of(&self, candidates: Vec<String>) -> Option<String> {
        let visit = self.visit()?;
        if visit.agent_of_the_step.is_some() {
            return None;
        }
        let refusing_agent = self.session.as_ref()?.agent.as_ref()?;
        candidates.into_iter().find(|candidate| {
            candidate != refusing_agent && !refused_agents_of(visit).contains(candidate)
        })
    }

    fn lacks_a_stand_in(&self, role: &str) -> bool {
        let some_agent_was_refused = self
            .visit()
            .is_some_and(|visit| !refused_agents_of(visit).is_empty());
        some_agent_was_refused && self.turn_is_due() && self.is_the_role_of_the_step(Some(role))
    }

    fn end_of_the_next_pause(&self, time: Timestamp) -> Timestamp {
        let outage = self
            .visit()
            .and_then(|visit| visit.provider_outage.as_ref());
        time + outage.map_or_else(ProviderOutage::first_pause, ProviderOutage::next_pause)
    }

    fn refuse_an_answer_that_waits_for_the_end_of_the_restore(
        &self,
        subject: &AttentionSubject,
    ) -> Result<(), TaskCommandRefusal> {
        let is_about_the_restore = match subject {
            AttentionSubject::RestoreHeld => true,
            AttentionSubject::StackRestoreFailed { .. } => self.stack_return.is_none(),
            _ => false,
        };
        if self.holds_the_step_for_a_restore() && !is_about_the_restore {
            return Err(TaskCommandRefusal::RestoreIsNotOver { task: self.number });
        }
        Ok(())
    }

    fn event_of_answer(
        &self,
        open_attention: &OpenAttention,
        answer: AttentionAnswer,
    ) -> Result<EventKind, TaskCommandRefusal> {
        self.refuse_an_answer_that_waits_for_the_end_of_the_restore(&open_attention.subject)?;
        let raised = open_attention.raised_by;
        let resolved_by_choice = |choice: String| EventKind::AttentionResolved {
            raised,
            choice: Some(choice),
            text: None,
        };
        Ok(match (&open_attention.subject, answer) {
            (AttentionSubject::StepApproval, AttentionAnswer::Option(option))
                if option == DecisionOption::APPROVE =>
            {
                self.refuse_while_messages_wait()?;
                EventKind::StepApproved
            }
            (AttentionSubject::StepApproval, AttentionAnswer::Option(option))
                if option == DecisionOption::REJECT =>
            {
                EventKind::StepRejected
            }
            (
                AttentionSubject::AttemptCeiling | AttentionSubject::ReturnCeiling,
                AttentionAnswer::Option(option),
            ) if option == DecisionOption::CONTINUE || option == DecisionOption::ABANDON => {
                resolved_by_choice(option)
            }
            (
                AttentionSubject::BaseGateRed
                | AttentionSubject::ConditionUnknown
                | AttentionSubject::StackSnapshotFailed
                | AttentionSubject::StackRestoreFailed { .. },
                AttentionAnswer::Option(option),
            ) if [
                DecisionOption::CONTINUE,
                DecisionOption::RETRY,
                DecisionOption::ABANDON,
            ]
            .contains(&option.as_str()) =>
            {
                resolved_by_choice(option)
            }
            (AttentionSubject::RestoreHeld, AttentionAnswer::Option(option))
                if self.held_restore_offers(&option) =>
            {
                resolved_by_choice(option)
            }
            (
                AttentionSubject::GateProtection | AttentionSubject::BranchNotReady,
                AttentionAnswer::Option(option),
            ) if option == DecisionOption::ACCEPT => {
                self.refuse_while_messages_wait()?;
                resolved_by_choice(option)
            }
            (
                AttentionSubject::GateProtection | AttentionSubject::BranchNotReady,
                AttentionAnswer::Option(option),
            ) if option == DecisionOption::REJECT || option == DecisionOption::ABANDON => {
                resolved_by_choice(option)
            }
            (AttentionSubject::BranchBehind, AttentionAnswer::Option(option))
                if [
                    DecisionOption::REBASE,
                    DecisionOption::MERGE,
                    DecisionOption::CONTINUE,
                    DecisionOption::ABANDON,
                ]
                .contains(&option.as_str()) =>
            {
                resolved_by_choice(option)
            }
            (
                AttentionSubject::CopySetupFailed
                | AttentionSubject::NoAgentEngaged
                | AttentionSubject::TurnTimedOut
                | AttentionSubject::TurnsKeepFailing
                | AttentionSubject::SignInRequired
                | AttentionSubject::ProviderUnavailable,
                AttentionAnswer::Option(option),
            ) if option == DecisionOption::RETRY || option == DecisionOption::ABANDON => {
                resolved_by_choice(option)
            }
            (AttentionSubject::AgentQuestion { asked }, AttentionAnswer::Option(option))
                if self.question_offers(*asked, &option) =>
            {
                resolved_by_choice(option)
            }
            (AttentionSubject::AgentQuestion { .. }, AttentionAnswer::Text(text)) => {
                EventKind::AttentionResolved {
                    raised,
                    choice: None,
                    text: Some(text),
                }
            }
            (AttentionSubject::Permission { request }, AttentionAnswer::Option(option))
                if self.permission_request_offers(request, &option) =>
            {
                EventKind::PermissionDecided {
                    request: request.clone(),
                    option,
                }
            }
            (
                AttentionSubject::StepApproval
                | AttentionSubject::AttemptCeiling
                | AttentionSubject::ReturnCeiling
                | AttentionSubject::CopySetupFailed
                | AttentionSubject::NoAgentEngaged
                | AttentionSubject::TurnTimedOut
                | AttentionSubject::TurnsKeepFailing
                | AttentionSubject::SignInRequired
                | AttentionSubject::ProviderUnavailable
                | AttentionSubject::GateProtection
                | AttentionSubject::BaseGateRed
                | AttentionSubject::ConditionUnknown
                | AttentionSubject::StackSnapshotFailed
                | AttentionSubject::RestoreHeld
                | AttentionSubject::StackRestoreFailed { .. }
                | AttentionSubject::BranchNotReady
                | AttentionSubject::BranchBehind
                | AttentionSubject::AgentQuestion { .. }
                | AttentionSubject::Permission { .. },
                AttentionAnswer::Option(option),
            ) => {
                return Err(TaskCommandRefusal::NoSuchOption {
                    task: self.number,
                    attention: raised,
                    option,
                });
            }
            _ => {
                return Err(TaskCommandRefusal::AnswerNotAccepted {
                    task: self.number,
                    attention: raised,
                });
            }
        })
    }

    fn refuse_when_closed(&self) -> Result<(), TaskCommandRefusal> {
        if self.is_open() {
            Ok(())
        } else {
            Err(TaskCommandRefusal::TaskClosed { task: self.number })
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

    fn refuse_while_messages_wait(&self) -> Result<(), TaskCommandRefusal> {
        match self.messages.unsent().count() {
            0 => Ok(()),
            messages => Err(TaskCommandRefusal::MessagesNotReadYet {
                task: self.number,
                messages,
            }),
        }
    }

    fn refuse_unless_queued(&self, message: u64) -> Result<(), TaskCommandRefusal> {
        self.refuse_when_closed()?;
        if self.messages.holds_unsent(message) {
            Ok(())
        } else {
            Err(TaskCommandRefusal::NoSuchQueuedMessage {
                task: self.number,
                message,
            })
        }
    }

    fn session_opening_of(&self, visit: &StepVisit) -> SessionOpening {
        SessionOpening {
            role: self.steps[visit.step].role.clone(),
            agent_of_the_step: visit
                .agent_of_the_step
                .as_ref()
                .map(|step_agent| step_agent.name.clone()),
            refused_agents: refused_agents_of(visit).to_vec(),
        }
    }

    fn effects_of_visit(&self, visit: &StepVisit) -> Vec<Effect> {
        let step = &self.steps[visit.step];
        match &visit.phase {
            StepPhase::ConditionRunning { .. } => vec![Effect::CheckCondition {
                step: step.id.clone(),
                commands: step.when.clone(),
            }],
            StepPhase::StackSnapshotRunning { .. } => vec![Effect::SaveStackState {
                number: visit.entered_by_event,
            }],
            StepPhase::Standing { .. } if visit.failed_engagement.is_some() => Vec::new(),
            StepPhase::Standing { .. } => match self.due_prompt(visit) {
                Some(prompt) if self.session_serves(&step.role) => vec![Effect::StartTurn {
                    step: step.id.clone(),
                    turn: self.last_turn + 1,
                    prompt,
                }],
                Some(_) => vec![Effect::OpenSession(self.session_opening_of(visit))],
                None => match visit.phase {
                    StepPhase::Standing {
                        cause: Standstill::ProviderPause { until },
                    } => vec![Effect::WaitForTheProvider { until }],
                    _ => Vec::new(),
                },
            },
            StepPhase::TurnRunning {
                turn,
                course:
                    TurnCourse {
                        stop_requested: true,
                        ..
                    },
                ..
            } => vec![Effect::CancelTurn { turn: *turn }],
            StepPhase::QuickCheckRunning(quick_check) => vec![Effect::RunQuickCheck {
                step: step.id.clone(),
                turn: quick_check.turn,
                commands: step.quick.clone(),
            }],
            StepPhase::GateRunning { .. } => vec![Effect::RunGate {
                step: step.id.clone(),
                attempt: visit.attempt,
                commands: step.gate.clone(),
            }],
            StepPhase::CountingTests { .. } => self.count_of_tests_to_run().into_iter().collect(),
            StepPhase::BranchCheckRunning { .. } => vec![Effect::CheckBranch {
                step: step.id.clone(),
            }],
            StepPhase::BranchSyncRunning {
                method,
                main_commit,
                ..
            } => vec![Effect::SynchronizeBranch {
                step: step.id.clone(),
                method: *method,
                main_commit: main_commit.clone(),
            }],
            StepPhase::StepCheckRunning { .. } => vec![Effect::CheckStep {
                step: step.id.clone(),
                comparison_point: self.comparison_point.clone(),
                protected_paths: self.protected_paths.clone(),
                looks_for_uncommitted_files: self.branch_the_step_has_to_leave_ready().is_some(),
            }],
            _ => Vec::new(),
        }
    }

    fn count_of_tests_to_run(&self) -> Option<Effect> {
        self.test_count_command
            .clone()
            .map(|command| Effect::CountTests { command })
    }

    fn due_prompt(&self, visit: &StepVisit) -> Option<TurnPrompt> {
        let stands_free_for_a_turn =
            matches!(visit.phase, StepPhase::Standing { .. }) && self.questions.is_empty();
        let harness_starts_the_turn = match &visit.phase {
            StepPhase::Standing {
                cause: Standstill::Quiet,
            } => visit.mode == StepMode::Auto && !visit.notes.is_empty(),
            StepPhase::Standing {
                cause: Standstill::RetryAsked,
            } => true,
            _ => false,
        };
        let turn_is_due =
            stands_free_for_a_turn && (harness_starts_the_turn || self.holds_words_of_the_human());
        turn_is_due.then(|| self.next_prompt(visit))
    }

    fn next_prompt(&self, visit: &StepVisit) -> TurnPrompt {
        let red_quick_check = (!self.red_commands_of_the_last_quick_check.is_empty()).then(|| {
            HarnessNote::RedQuickCheck {
                red_commands: self.red_commands_of_the_last_quick_check.clone(),
            }
        });
        TurnPrompt {
            notes: red_quick_check
                .into_iter()
                .chain(visit.notes.iter().cloned())
                .collect(),
            answers: self.answers_to_deliver.clone(),
            messages: self
                .messages
                .unsent()
                .filter_map(|message| message.text.clone())
                .collect(),
        }
    }

    fn turn_is_due(&self) -> bool {
        self.copy == CopyState::Ready
            && self.base_gate == BaseGate::Settled
            && self
                .visit()
                .is_some_and(|visit| self.due_prompt(visit).is_some())
    }

    fn holds_words_of_the_human(&self) -> bool {
        !self.answers_to_deliver.is_empty() || self.holds_unsent_messages()
    }

    fn holds_unsent_messages(&self) -> bool {
        self.messages.unsent().next().is_some()
    }

    fn session_serves(&self, role: &str) -> bool {
        self.session.as_ref().is_some_and(|session| {
            session.role == role && !session.awaits_a_new_choice_of_the_agent
        })
    }

    fn is_the_role_of_the_step(&self, role: Option<&str>) -> bool {
        self.current_step()
            .is_some_and(|step| role == Some(step.role.as_str()))
    }

    fn is_open(&self) -> bool {
        matches!(
            self.activity,
            Activity::Entering { .. } | Activity::OnStep(_)
        )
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

    fn failed_engagement(&self) -> Option<&FailedEngagement> {
        self.visit()
            .and_then(|visit| visit.failed_engagement.as_ref())
    }

    fn step_is_under_review(&self) -> bool {
        matches!(self.phase(), Some(StepPhase::AwaitingApproval(_)))
    }

    fn takes_remarks(&self) -> bool {
        self.step_is_under_review() || matches!(self.activity, Activity::Closed { .. })
    }

    fn takes_the_ready_signal_of_the_human(&self) -> bool {
        !self.is_leaving_the_step()
            && matches!(
                self.phase(),
                Some(
                    StepPhase::TurnRunning { .. }
                        | StepPhase::QuickCheckRunning(_)
                        | StepPhase::Standing { .. }
                        | StepPhase::AtAttemptCeiling { .. }
                )
            )
    }

    fn asked_question(&self, asked: u64) -> Option<&AskedQuestion> {
        self.questions
            .iter()
            .find(|asked_question| asked_question.asked == asked)
    }

    fn question_offers(&self, asked: u64, option_id: &str) -> bool {
        self.asked_question(asked)
            .is_some_and(|asked_question| asked_question.question.option_text(option_id).is_some())
    }

    fn permission_request(&self, request: &str) -> Option<&PermissionRequest> {
        self.permission_requests
            .iter()
            .find(|permission_request| permission_request.request == request)
    }

    fn permission_request_offers(&self, request: &str, option_id: &str) -> bool {
        self.permission_request(request)
            .is_some_and(|permission_request| {
                permission_request
                    .options
                    .iter()
                    .any(|option| option.id == option_id)
            })
    }

    fn runs_turn(&self, turn: Option<u64>) -> bool {
        matches!(
            self.phase(),
            Some(StepPhase::TurnRunning { turn: running, .. }) if turn == Some(*running)
        )
    }

    fn runs_gate_attempt(&self, attempt: Option<u64>) -> bool {
        self.visit().is_some_and(|visit| {
            matches!(visit.phase, StepPhase::GateRunning { .. }) && attempt == Some(visit.attempt)
        })
    }

    fn runs_the_gate_of(&self, occurrence: &Occurrence) -> bool {
        self.is_written_on_the_current_step(occurrence)
            && self.runs_gate_attempt(occurrence.attempt)
    }

    fn runs_quick_check_after(&self, turn: Option<u64>) -> bool {
        matches!(
            self.phase(),
            Some(StepPhase::QuickCheckRunning(quick_check)) if turn == Some(quick_check.turn)
        )
    }

    fn runs_the_quick_check_of(&self, occurrence: &Occurrence) -> bool {
        self.is_written_on_the_current_step(occurrence)
            && self.runs_quick_check_after(occurrence.turn)
    }

    fn runs_the_base_gate(&self) -> bool {
        self.is_open()
            && self.copy == CopyState::Ready
            && matches!(self.base_gate, BaseGate::Due { .. })
    }

    fn runs_the_base_gate_of(&self, occurrence: &Occurrence) -> bool {
        self.is_written_on_the_current_step(occurrence) && self.runs_the_base_gate()
    }

    fn runs_the_test_count(&self) -> bool {
        self.counts_the_tests_before_the_work()
            || matches!(self.phase(), Some(StepPhase::CountingTests { .. }))
    }

    fn counts_the_tests_before_the_work(&self) -> bool {
        self.is_open()
            && self.copy == CopyState::Ready
            && matches!(self.base_gate, BaseGate::CountDue { .. })
    }

    fn runs_the_test_count_of(&self, occurrence: &Occurrence) -> bool {
        self.is_written_on_the_current_step(occurrence) && self.runs_the_test_count()
    }

    fn runs_the_step_check(&self) -> bool {
        matches!(self.phase(), Some(StepPhase::StepCheckRunning { .. }))
    }

    fn is_written_on_the_current_step(&self, occurrence: &Occurrence) -> bool {
        self.current_step()
            .is_some_and(|step| occurrence.step.as_deref() == Some(step.id.as_str()))
    }

    fn is_the_current_turn(&self, turn: u64) -> bool {
        match self.phase() {
            Some(StepPhase::Standing { .. }) => self.turn_is_due() && turn == self.last_turn + 1,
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

    fn agent_milliseconds_until(&self, moment: Timestamp) -> u64 {
        let milliseconds_of_running_turn = match self.phase() {
            Some(StepPhase::TurnRunning { started_at, .. }) => {
                milliseconds_between(*started_at, moment)
            }
            _ => 0,
        };
        self.agent_milliseconds + milliseconds_of_running_turn
    }

    fn count_the_wait_for_the_human(&mut self, moment: Timestamp) {
        if self.paused || !self.waits_for_the_human() {
            self.human_wait_milliseconds = self.human_wait_milliseconds_until(moment);
            self.waiting_for_the_human_since = None;
        } else if self.waiting_for_the_human_since.is_none() {
            self.waiting_for_the_human_since = Some(moment);
        }
    }

    fn waits_for_the_human(&self) -> bool {
        self.attentions
            .iter()
            .any(|open_attention| match open_attention.subject {
                AttentionSubject::ProviderUnavailable => {
                    self.only_the_human_can_repeat_the_turn_after_an_outage()
                }
                _ => true,
            })
    }

    fn only_the_human_can_repeat_the_turn_after_an_outage(&self) -> bool {
        matches!(
            self.phase(),
            Some(StepPhase::Standing {
                cause: Standstill::ProviderUnavailable,
            })
        ) && !self.turn_is_due()
    }

    fn human_wait_milliseconds_until(&self, moment: Timestamp) -> u64 {
        let milliseconds_of_open_wait =
            self.waiting_for_the_human_since.map_or(0, |waiting_since| {
                milliseconds_between(waiting_since, moment)
            });
        self.human_wait_milliseconds + milliseconds_of_open_wait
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

    fn cancellation_of_quick_check(&self, time: Timestamp, turn: u64) -> Occurrence {
        self.occurrence_of_quick_check(
            time,
            turn,
            EventKind::CheckCancelled {
                check: CheckKind::Quick,
            },
        )
    }

    fn occurrence_of_quick_check(&self, time: Timestamp, turn: u64, kind: EventKind) -> Occurrence {
        let mut occurrence = if self.runs_quick_check_after(Some(turn)) {
            self.occurrence_on_current_step(time, kind)
        } else {
            self.occurrence(time, kind)
        };
        occurrence.turn = Some(turn);
        occurrence
    }
}

fn accepted_work_of(continues: Option<&ContinuedTask>) -> Option<AcceptedWork> {
    continues.and_then(|continued_task| continued_task.accepted_work.clone())
}

fn refused_agents_of(visit: &StepVisit) -> &[String] {
    visit
        .provider_outage
        .as_ref()
        .map_or(&[], |outage| &outage.refused_agents)
}

fn milliseconds_between(earlier: Timestamp, later: Timestamp) -> u64 {
    u64::try_from(later.duration_since(earlier).as_millis()).unwrap_or(0)
}
