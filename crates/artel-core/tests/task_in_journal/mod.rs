#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;

use artel_core::data_directory::DataDirectory;
use artel_core::journal::Journal;
use artel_core::settings::{ProjectSettings, SharedSettings};
use artel_core::task::{
    Effect, ReadySignal, TaskCommand, TaskCommandRefusal, TaskState, TurnPrompt,
};
use artel_core::workflow::WorkflowTemplate;
use artel_proto::{CopyScript, Event, EventKind, Occurrence};
use jiff::{SignedDuration, Timestamp};
use tempfile::TempDir;

pub const TASK_NUMBER: u64 = 1;
pub const TASK_TITLE: &str = "Подписка с курсором";
pub const OUTPUT_TAIL_LINES: u32 = 200;

const SHARED_CONFIG: &str = r#"
[agents.claude]
kind = "acp"
command = ["claude-acp"]

[agents.codex]
kind = "acp"
command = ["codex-acp"]

[roles]
implement = ["claude", "codex"]
review = { candidates = ["codex"], not_same_as = "implement" }
"#;

const SECONDS_BETWEEN_EVENTS: i64 = 10;

pub struct TaskInJournal {
    _temporary_directory: TempDir,
    journal: Journal,
    state: TaskState,
    now: Timestamp,
}

impl TaskInJournal {
    pub fn created_from(feature_template: &str) -> Self {
        let temporary_directory = tempfile::tempdir().unwrap();
        let config_directory = temporary_directory.path().join("config");
        write_file(config_directory.join("config.toml"), SHARED_CONFIG);
        write_file(
            temporary_directory
                .path()
                .join("data/workflows/feature.toml"),
            feature_template,
        );
        let shared_settings =
            SharedSettings::load(&config_directory, &temporary_directory.path().join("home"))
                .unwrap();
        let data_directory =
            DataDirectory::initialize(temporary_directory.path().join("data")).unwrap();
        let project_directory = data_directory.project_directory("demo").unwrap();
        let project_settings = ProjectSettings::load(&project_directory, &shared_settings).unwrap();
        let template = WorkflowTemplate::find(
            "feature",
            &project_directory,
            &data_directory,
            project_settings.roles(),
        )
        .unwrap();
        let now: Timestamp = "2026-12-23T10:00:00Z".parse().unwrap();
        let mut journal = Journal::open(&project_directory, now).unwrap();
        for occurrence in TaskState::creation(TASK_NUMBER, TASK_TITLE, &template, now) {
            journal.append(occurrence).unwrap();
        }
        let state = TaskState::fold(TASK_NUMBER, &journal.read_after(0).unwrap()).unwrap();
        Self {
            _temporary_directory: temporary_directory,
            journal,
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
        self.journal.read_after(0).unwrap()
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
        self.journal.append(occurrence).unwrap()
    }

    pub fn next_moment(&mut self) -> Timestamp {
        self.now += SignedDuration::from_secs(SECONDS_BETWEEN_EVENTS);
        self.now
    }

    pub fn render(&self, prompt: &TurnPrompt) -> String {
        prompt
            .render(|output| self.journal.read_body(output), OUTPUT_TAIL_LINES)
            .unwrap()
    }

    pub fn prepare_the_copy(&mut self) {
        self.handle(TaskCommand::RecordCopyScript {
            script: CopyScript::Setup,
            exit_code: Some(0),
        });
    }

    pub fn open_session_for(&mut self, role: &str, agent: &str) {
        self.handle(TaskCommand::RecordSessionOpened {
            role: role.to_owned(),
            agent: agent.to_owned(),
            model: None,
            session: format!("session-of-{agent}"),
        });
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
                duration_milliseconds: 1_500,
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
                Some(body) if position == 0 => {
                    self.journal.append_with_body(occurrence, body).unwrap()
                }
                _ => self.journal.append(occurrence).unwrap(),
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

pub fn kinds(events: &[Event]) -> Vec<EventKind> {
    events
        .iter()
        .map(|event| event.occurrence.kind.clone())
        .collect()
}

fn write_file(path: PathBuf, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}
