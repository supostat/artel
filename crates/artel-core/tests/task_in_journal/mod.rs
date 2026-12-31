#![allow(dead_code)]

mod demo_project;

use artel_core::attention::{AttentionAnswer, AttentionItem};
use artel_core::settings::ProjectSettings;
use artel_core::task::{
    Continuation, Effect, HarnessNote, NewTask, ReadySignal, SessionOpening, StartOfWork,
    TaskCommand, TaskCommandRefusal, TaskState, TurnPrompt,
};
use artel_proto::{
    BodyReference, CheckedBranch, ContinuedTask, CopyScript, Event, EventKind, FinishedSync,
    MessageDelivery, Occurrence, ProviderFailure, UnverifiedJournalReason,
};
use jiff::{SignedDuration, Timestamp};

pub use demo_project::DemoProject;

pub const TASK_NUMBER: u64 = 1;
pub const TASK_TITLE: &str = "Подписка с курсором";
pub const PROVIDER_FAILURE_TEXT: &str = "API Error: Connection refused";
pub const OUTPUT_TAIL_LINES: u32 = 200;

pub const SECONDS_BETWEEN_EVENTS: i64 = 10;

pub const PLAIN_INTERRUPTION: EventKind = EventKind::TurnInterrupted {
    failure: None,
    next_agent: None,
    next_turn_at: None,
};

pub struct TaskInJournal {
    project: DemoProject,
    state: TaskState,
    start_of_work: StartOfWork,
    now: Timestamp,
}

impl TaskInJournal {
    pub fn created_from(feature_template: &str) -> Self {
        Self::created_in(DemoProject::with_feature_template(feature_template))
    }

    pub fn created_in(project: DemoProject) -> Self {
        let creation = Self::creation_in(&project, None);
        Self::recorded_in(project, creation)
    }

    pub fn created_to_continue(project: DemoProject, continues: ContinuedTask) -> Self {
        let continuation = Continuation {
            continues,
            remarks: Vec::new(),
        };
        let creation = Self::creation_in(&project, Some(continuation));
        Self::recorded_in(project, creation)
    }

    pub fn created_before_the_finish_was_recorded(feature_template: &str) -> Self {
        let project = DemoProject::with_feature_template(feature_template);
        let mut creation = Self::creation_in(&project, None);
        let EventKind::TaskCreated { finish, sync, .. } = &mut creation[0].kind else {
            panic!("first occurrence: {:?}", creation[0]);
        };
        *finish = None;
        *sync = None;
        Self::recorded_in(project, creation)
    }

    pub fn created_before_the_sync_was_recorded(feature_template: &str) -> Self {
        let project = DemoProject::with_feature_template(feature_template);
        let mut creation = Self::creation_in(&project, None);
        let EventKind::TaskCreated { sync, .. } = &mut creation[0].kind else {
            panic!("first occurrence: {:?}", creation[0]);
        };
        *sync = None;
        Self::recorded_in(project, creation)
    }

    fn creation_in(project: &DemoProject, continuation: Option<Continuation>) -> Vec<Occurrence> {
        TaskState::creation(
            NewTask {
                number: TASK_NUMBER,
                title: TASK_TITLE.to_owned(),
                existing_branch: None,
                continuation,
            },
            &project.feature_template,
            &project.settings,
            project.opened_at,
        )
    }

    fn recorded_in(mut project: DemoProject, creation: Vec<Occurrence>) -> Self {
        let now = project.opened_at;
        for occurrence in creation {
            project.journal.append(occurrence).unwrap();
        }
        let state = TaskState::fold(TASK_NUMBER, &project.journal.read_after(0).unwrap()).unwrap();
        Self {
            project,
            state,
            start_of_work: StartOfWork::Allowed,
            now,
        }
    }

    pub fn state(&self) -> &TaskState {
        &self.state
    }

    pub fn settings(&self) -> &ProjectSettings {
        &self.project.settings
    }

    pub fn effects(&self) -> Vec<Effect> {
        self.state.pending_effects()
    }

    pub fn only_effect(&self) -> Effect {
        let mut effects = self.effects();
        assert_eq!(effects.len(), 1, "effects: {effects:?}");
        effects.remove(0)
    }

    pub fn holds_back(&self, effect: &Effect) -> bool {
        self.state.holds_back(effect, self.start_of_work)
    }

    pub fn holds_back_its_only_effect(&self) -> bool {
        self.holds_back(&self.only_effect())
    }

    pub fn ask_the_human_about_the_files_of_the_project(&mut self) {
        self.start_of_work = StartOfWork::WaitsForAnAnswerAboutFiles;
    }

    pub fn ask_the_human_about_the_processes_of_a_lost_agent(&mut self) {
        self.start_of_work = StartOfWork::WaitsForAnAnswerAboutProcesses;
    }

    pub fn ask_the_human_about_the_journal_of_the_project(&mut self) {
        let found_at = self.next_moment();
        let found = self.record(
            vec![Occurrence::new(
                found_at,
                EventKind::UnverifiedJournalFound {
                    reason: UnverifiedJournalReason::RecordMissing,
                    lines: 1,
                },
            )],
            None,
        )[0]
        .sequence_number;
        self.start_of_work = StartOfWork::WaitsForAnAnswerAboutTheJournal { found };
    }

    pub fn accept_the_journal_of_the_project(&mut self) -> Vec<Event> {
        let StartOfWork::WaitsForAnAnswerAboutTheJournal { found } = self.start_of_work else {
            panic!("nobody asked about the journal: {:?}", self.start_of_work);
        };
        self.start_of_work = StartOfWork::Allowed;
        let accepted_at = self.next_moment();
        self.record(
            vec![Occurrence::new(
                accepted_at,
                EventKind::UnverifiedJournalAccepted { found },
            )],
            None,
        );
        let consequences = self.state.consequences(accepted_at, self.start_of_work);
        self.record(consequences, None)
    }

    pub fn answer_about_the_files_of_the_project(&mut self) -> Vec<Event> {
        self.go_on_after_the_answer()
    }

    pub fn answer_about_the_processes_of_a_lost_agent(&mut self) -> Vec<Event> {
        self.go_on_after_the_answer()
    }

    fn go_on_after_the_answer(&mut self) -> Vec<Event> {
        self.start_of_work = StartOfWork::Allowed;
        let answered_at = self.next_moment();
        let consequences = self.state.consequences(answered_at, self.start_of_work);
        self.record(consequences, None)
    }

    pub fn events(&self) -> Vec<Event> {
        self.project.journal.read_after(0).unwrap()
    }

    pub fn folded_from_the_journal(&self) -> TaskState {
        TaskState::fold(TASK_NUMBER, &self.events()).unwrap()
    }

    pub fn handle(&mut self, command: TaskCommand) -> Vec<Event> {
        self.try_handle(command).unwrap()
    }

    pub fn try_handle(&mut self, command: TaskCommand) -> Result<Vec<Event>, TaskCommandRefusal> {
        let moment = self.next_moment();
        let occurrences = self.state.decide(command, moment, self.start_of_work)?;
        Ok(self.record(occurrences, None))
    }

    pub fn handle_with_output(&mut self, command: TaskCommand, output: &str) -> Vec<Event> {
        let moment = self.next_moment();
        let occurrences = self
            .state
            .decide(command, moment, self.start_of_work)
            .unwrap();
        self.record(occurrences, Some(output.as_bytes()))
    }

    pub fn restart_the_daemon(&mut self) -> Vec<Event> {
        let restarted_at = self.next_moment();
        let mut recorded = self.record(
            vec![Occurrence::new(
                restarted_at,
                EventKind::DaemonStarted { keeps_ledger: true },
            )],
            None,
        );
        self.state = self.folded_from_the_journal();
        let consequences = self.state.consequences(restarted_at, self.start_of_work);
        recorded.extend(self.record(consequences, None));
        recorded
    }

    pub fn let_happen(&mut self, kind: EventKind) -> Vec<Event> {
        let happened = Occurrence {
            task: Some(TASK_NUMBER),
            ..Occurrence::new(self.next_moment(), kind)
        };
        let mut recorded = self.record(vec![happened], None);
        let consequences = self.state.consequences(self.now, self.start_of_work);
        recorded.extend(self.record(consequences, None));
        recorded
    }

    pub fn append_without_applying(&mut self, occurrence: Occurrence) -> Event {
        self.project.journal.append(occurrence).unwrap()
    }

    pub fn next_moment(&mut self) -> Timestamp {
        self.now += SignedDuration::from_secs(SECONDS_BETWEEN_EVENTS);
        self.now
    }

    pub fn body_text(&self, body: &BodyReference) -> String {
        String::from_utf8(self.project.journal.read_body(body).unwrap()).unwrap()
    }

    pub fn render(&self, prompt: &TurnPrompt) -> String {
        prompt
            .render(
                |output| self.project.journal.read_body(output),
                OUTPUT_TAIL_LINES,
            )
            .unwrap()
    }

    pub fn prepare_the_copy_on_branch(&mut self, branch: &str) {
        self.prepare_the_copy_made_from(None, branch);
    }

    pub fn prepare_the_copy_made_from(&mut self, base_branch: Option<&str>, branch: &str) {
        let copy_created = Occurrence {
            task: Some(TASK_NUMBER),
            ..Occurrence::new(
                self.next_moment(),
                EventKind::CopyCreated {
                    directory: "/copies/demo-1".to_owned(),
                    branch: branch.to_owned(),
                    base: "0a1b2c".to_owned(),
                    base_branch: base_branch.map(str::to_owned),
                },
            )
        };
        self.record(vec![copy_created], None);
        self.prepare_the_copy();
    }

    pub fn prepare_the_copy(&mut self) {
        self.handle(TaskCommand::RecordCopyScript {
            script: CopyScript::Setup,
            exit_code: Some(0),
            timed_out: false,
        });
    }

    pub fn only_attention_item(&self) -> AttentionItem {
        let mut attention_items = self.state.attention_items();
        assert_eq!(attention_items.len(), 1, "items: {attention_items:?}");
        attention_items.remove(0)
    }

    pub fn answer(&mut self, attention: u64, option_id: &str) -> Vec<Event> {
        self.handle(TaskCommand::AnswerAttention {
            attention,
            answer: AttentionAnswer::option(option_id),
        })
    }

    pub fn queue_message(&mut self, delivery: MessageDelivery, text: &str) -> u64 {
        let events = self.handle_with_output(TaskCommand::QueueMessage { delivery }, text);
        events[0].sequence_number
    }

    pub fn connect_tools(&mut self) {
        self.handle(TaskCommand::RecordToolsConnected);
    }

    pub fn open_session_for(&mut self, role: &str, agent: &str) {
        self.handle(TaskCommand::RecordSessionOpened {
            role: role.to_owned(),
            agent: agent.to_owned(),
            model: None,
            session: format!("session-of-{agent}"),
        });
    }

    pub fn due_prompt(&self) -> TurnPrompt {
        let Effect::StartTurn { prompt, .. } = self.only_effect() else {
            panic!("no turn is due: {:?}", self.effects());
        };
        prompt
    }

    pub fn start_the_due_turn(&mut self) -> u64 {
        let Effect::StartTurn { turn, .. } = self.only_effect() else {
            panic!("no turn is due: {:?}", self.effects());
        };
        self.handle(TaskCommand::RecordTurnStarted { turn });
        turn
    }

    pub fn end_turn(&mut self, turn: u64) -> Vec<Event> {
        self.handle(TaskCommand::RecordTurnEnded {
            turn,
            stop_reason: "end_turn".to_owned(),
            usage: None,
        })
    }

    pub fn interrupt_turn(&mut self, turn: u64, failure: &str) -> Vec<Event> {
        self.handle_with_output(plain_interruption_of(turn), failure)
    }

    pub fn refuse_the_turn(
        &mut self,
        turn: u64,
        provider_failure: ProviderFailure,
        candidates: &[&str],
    ) -> Vec<Event> {
        self.handle_with_output(
            TaskCommand::RecordTurnInterrupted {
                turn,
                provider_failure: Some(provider_failure),
                candidates: candidates.iter().map(|agent| (*agent).to_owned()).collect(),
            },
            PROVIDER_FAILURE_TEXT,
        )
    }

    pub fn call_a_tool(&mut self, turn: u64) {
        let time = self.next_moment();
        let step = self.state.current_step().unwrap().id.clone();
        let tool_call = Occurrence {
            task: Some(TASK_NUMBER),
            step: Some(step),
            turn: Some(turn),
            ..Occurrence::new(
                time,
                EventKind::ToolCall {
                    call: "call-1".to_owned(),
                    title: None,
                    kind: None,
                    status: None,
                },
            )
        };
        self.record(vec![tool_call], None);
        let consequences = self.state.consequences(time, self.start_of_work);
        self.record(consequences, None);
    }

    pub fn let_time_pass(&mut self, seconds: i64) -> Vec<Event> {
        self.now += SignedDuration::from_secs(seconds);
        let consequences = self.state.consequences(self.now, self.start_of_work);
        self.record(consequences, None)
    }

    pub fn now(&self) -> Timestamp {
        self.now
    }

    pub fn fail_to_engage(&mut self, role: &str) -> Vec<Event> {
        self.handle(TaskCommand::RecordEngagementFailed {
            role: role.to_owned(),
            reason: "no agent of the role could be engaged".to_owned(),
        })
    }

    pub fn run_a_turn_with_the_ready_signal_of_the_agent(&mut self) -> Vec<Event> {
        let turn = self.start_the_due_turn();
        self.handle(TaskCommand::SignalReady(ReadySignal::FromAgent { turn }));
        self.end_turn(turn)
    }

    pub fn finish_the_gate(&mut self, passed: bool) -> Vec<Event> {
        let Effect::RunGate { attempt, .. } = self.only_effect() else {
            panic!("no gate is due: {:?}", self.effects());
        };
        self.handle(TaskCommand::RecordGateFinished { attempt, passed })
    }

    pub fn fail_the_gate_on(&mut self, command: &str, exit_code: i32, output: &str) -> Vec<Event> {
        let Effect::RunGate { attempt, .. } = self.only_effect() else {
            panic!("no gate is due: {:?}", self.effects());
        };
        self.handle_with_output(
            TaskCommand::RecordGateCommand {
                attempt,
                command: command.to_owned(),
                exit_code: Some(exit_code),
                timed_out: false,
                duration_milliseconds: 1_500,
            },
            output,
        );
        self.handle(TaskCommand::RecordGateFinished {
            attempt,
            passed: false,
        })
    }

    pub fn turn_of_the_due_quick_check(&self) -> u64 {
        let Effect::RunQuickCheck { turn, .. } = self.only_effect() else {
            panic!("no quick check is due: {:?}", self.effects());
        };
        turn
    }

    pub fn fail_the_quick_check_on(&mut self, command: &str, output: &str) {
        let turn = self.turn_of_the_due_quick_check();
        self.handle_with_output(
            TaskCommand::RecordQuickCheckCommand {
                turn,
                command: command.to_owned(),
                exit_code: Some(1),
                timed_out: false,
                duration_milliseconds: 1_500,
            },
            output,
        );
    }

    pub fn finish_the_quick_check(&mut self, passed: bool) -> Vec<Event> {
        let turn = self.turn_of_the_due_quick_check();
        self.handle(TaskCommand::RecordQuickCheckFinished { turn, passed })
    }

    pub fn save_a_checkpoint(&mut self, commit: &str) {
        let checkpoint_saved = Occurrence {
            task: Some(TASK_NUMBER),
            ..Occurrence::new(
                self.next_moment(),
                EventKind::CheckpointSaved {
                    reference: "refs/checkpoints/1/1".to_owned(),
                    commit: Some(commit.to_owned()),
                },
            )
        };
        self.record(vec![checkpoint_saved], None);
    }

    pub fn finish_the_step_check(&mut self, commit: &str, protected_files: &[&str]) -> Vec<Event> {
        self.end_the_step_check(commit, protected_files, None)
    }

    pub fn finish_the_last_step_check(
        &mut self,
        commit: &str,
        protected_files: &[&str],
        uncommitted: &[&str],
    ) -> Vec<Event> {
        self.end_the_step_check(commit, protected_files, Some(owned(uncommitted)))
    }

    fn end_the_step_check(
        &mut self,
        commit: &str,
        protected_files: &[&str],
        uncommitted: Option<Vec<String>>,
    ) -> Vec<Event> {
        let Effect::CheckStep {
            looks_for_uncommitted_files,
            ..
        } = self.only_effect()
        else {
            panic!("no step check is due: {:?}", self.effects());
        };
        assert_eq!(looks_for_uncommitted_files, uncommitted.is_some());
        self.handle(TaskCommand::RecordStepCheck {
            commit: commit.to_owned(),
            protected_files: owned(protected_files),
            uncommitted,
        })
    }

    pub fn finish_the_branch_check(&mut self, checked_branch: CheckedBranch) -> Vec<Event> {
        let Effect::CheckBranch { .. } = self.only_effect() else {
            panic!("no branch check is due: {:?}", self.effects());
        };
        self.handle(TaskCommand::RecordBranchCheck(checked_branch))
    }

    pub fn finish_the_sync(&mut self, finished_sync: FinishedSync) -> Vec<Event> {
        self.end_the_sync(finished_sync, "")
    }

    pub fn end_the_sync(&mut self, finished_sync: FinishedSync, output: &str) -> Vec<Event> {
        let Effect::SynchronizeBranch { .. } = self.only_effect() else {
            panic!("no sync is due: {:?}", self.effects());
        };
        self.handle_with_output(TaskCommand::RecordBranchSync(finished_sync), output)
    }

    pub fn count_the_tests(&mut self, tests: u64) -> Vec<Event> {
        self.end_the_count(Some(0), false, Some(tests), &tests.to_string())
    }

    pub fn fail_to_count_the_tests(
        &mut self,
        exit_code: Option<i32>,
        timed_out: bool,
        output: &str,
    ) -> Vec<Event> {
        self.end_the_count(exit_code, timed_out, None, output)
    }

    pub fn print_the_number_of_tests(
        &mut self,
        exit_code: Option<i32>,
        timed_out: bool,
        tests: Option<u64>,
        output: &str,
    ) {
        let Effect::CountTests { command } = self.only_effect() else {
            panic!("no count of tests is due: {:?}", self.effects());
        };
        self.handle_with_output(
            TaskCommand::RecordTestCountCommand {
                command,
                exit_code,
                timed_out,
                duration_milliseconds: 1_500,
                tests,
            },
            output,
        );
    }

    fn end_the_count(
        &mut self,
        exit_code: Option<i32>,
        timed_out: bool,
        tests: Option<u64>,
        output: &str,
    ) -> Vec<Event> {
        self.print_the_number_of_tests(exit_code, timed_out, tests, output);
        self.handle(TaskCommand::RecordTestCountFinished {
            passed: tests.is_some(),
        })
    }

    pub fn time_out_the_gate_on(&mut self, command: &str, output: &str) -> Vec<Event> {
        let Effect::RunGate { attempt, .. } = self.only_effect() else {
            panic!("no gate is due: {:?}", self.effects());
        };
        self.handle_with_output(
            TaskCommand::RecordGateCommand {
                attempt,
                command: command.to_owned(),
                exit_code: None,
                timed_out: true,
                duration_milliseconds: 900_000,
            },
            output,
        );
        self.handle(TaskCommand::RecordGateFinished {
            attempt,
            passed: false,
        })
    }

    fn record(
        &mut self,
        occurrences: Vec<Occurrence>,
        body_of_the_first: Option<&[u8]>,
    ) -> Vec<Event> {
        let mut recorded = Vec::new();
        for (occurrence, position) in occurrences.into_iter().zip(0..) {
            let position: usize = position;
            let event = match body_of_the_first {
                Some(body) if position == 0 => self
                    .project
                    .journal
                    .append_with_body(occurrence, body)
                    .unwrap(),
                _ => self.project.journal.append(occurrence).unwrap(),
            };
            self.state.apply(&event);
            recorded.push(event);
        }
        assert_eq!(
            self.state,
            self.folded_from_the_journal(),
            "the state built event by event must equal the fold of the journal"
        );
        recorded
    }
}

pub fn owned(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| (*text).to_owned()).collect()
}

pub fn plain_interruption_of(turn: u64) -> TaskCommand {
    TaskCommand::RecordTurnInterrupted {
        turn,
        provider_failure: None,
        candidates: Vec::new(),
    }
}

pub fn session_for(role: &str) -> Effect {
    Effect::OpenSession(SessionOpening {
        role: role.to_owned(),
        agent_of_the_step: None,
        refused_agents: Vec::new(),
    })
}

pub fn session_for_the_agent_of_the_step(role: &str, agent: &str) -> Effect {
    Effect::OpenSession(SessionOpening {
        role: role.to_owned(),
        agent_of_the_step: Some(agent.to_owned()),
        refused_agents: Vec::new(),
    })
}

pub fn prompt_of(note: HarnessNote) -> TurnPrompt {
    TurnPrompt {
        notes: vec![note],
        answers: Vec::new(),
        messages: Vec::new(),
    }
}

pub fn kinds(events: &[Event]) -> Vec<EventKind> {
    events
        .iter()
        .map(|event| event.occurrence.kind.clone())
        .collect()
}
