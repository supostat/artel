#![allow(dead_code)]

mod demo_project;

use artel_core::attention::{AttentionAnswer, AttentionItem};
use artel_core::task::{
    Effect, HarnessNote, ReadySignal, TaskCommand, TaskCommandRefusal, TaskState, TurnPrompt,
};
use artel_proto::{BodyReference, CopyScript, Event, EventKind, MessageDelivery, Occurrence};
use jiff::{SignedDuration, Timestamp};

pub use demo_project::DemoProject;

pub const TASK_NUMBER: u64 = 1;
pub const TASK_TITLE: &str = "Подписка с курсором";
pub const OUTPUT_TAIL_LINES: u32 = 200;

pub const SECONDS_BETWEEN_EVENTS: i64 = 10;

pub struct TaskInJournal {
    project: DemoProject,
    state: TaskState,
    now: Timestamp,
}

impl TaskInJournal {
    pub fn created_from(feature_template: &str) -> Self {
        let mut project = DemoProject::with_feature_template(feature_template);
        let now = project.opened_at;
        let creation = TaskState::creation(TASK_NUMBER, TASK_TITLE, &project.feature_template, now);
        for occurrence in creation {
            project.journal.append(occurrence).unwrap();
        }
        let state = TaskState::fold(TASK_NUMBER, &project.journal.read_after(0).unwrap()).unwrap();
        Self {
            project,
            state,
            now,
        }
    }

    pub fn state(&self) -> &TaskState {
        &self.state
    }

    pub fn effects(&self) -> Vec<Effect> {
        self.state.pending_effects()
    }

    pub fn only_effect(&self) -> Effect {
        let mut effects = self.effects();
        assert_eq!(effects.len(), 1, "effects: {effects:?}");
        effects.remove(0)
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
        let occurrences = self.state.decide(command, moment)?;
        Ok(self.record(occurrences, None))
    }

    pub fn handle_with_output(&mut self, command: TaskCommand, output: &str) -> Vec<Event> {
        let moment = self.next_moment();
        let occurrences = self.state.decide(command, moment).unwrap();
        self.record(occurrences, Some(output.as_bytes()))
    }

    pub fn restart_the_daemon(&mut self) -> Vec<Event> {
        let restarted_at = self.next_moment();
        let mut recorded = self.record(
            vec![Occurrence::new(restarted_at, EventKind::DaemonStarted)],
            None,
        );
        self.state = self.folded_from_the_journal();
        let consequences = self.state.consequences(restarted_at);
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
        self.handle_with_output(TaskCommand::RecordTurnInterrupted { turn }, failure)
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
