mod task_in_journal;

use std::collections::BTreeMap;

use artel_core::attention::{AttentionAnswer, DecisionOption};
use artel_core::gate_statistics::{AgentInRole, GateStatistics, GateTally};
use artel_core::task::{Effect, NewTask, ReadySignal, StartOfWork, TaskCommand, TaskState};
use artel_proto::{CopyScript, Event};
use jiff::{SignedDuration, Timestamp};
use task_in_journal::{DemoProject, SECONDS_BETWEEN_EVENTS, TaskInJournal};

const IMPLEMENT_THEN_REVIEW: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["cargo test"]
base_gate = false
max_attempts = 2

[[step]]
id = "review"
role = "review"
instruction = "Проверь."
gate = ["cargo clippy"]
base_gate = false
approve = "always"
on_fail = "implement"
"#;

const SMOOTH_TASK: u64 = 1;
const TASK_STOPPED_AT_THE_CEILING: u64 = 2;
const TASK_RETURNED_BY_THE_REVIEW: u64 = 3;

struct TasksInJournal {
    project: DemoProject,
    states: BTreeMap<u64, TaskState>,
    now: Timestamp,
}

impl TasksInJournal {
    fn with_prepared_copies(task_numbers: &[u64]) -> Self {
        let project = DemoProject::with_feature_template(IMPLEMENT_THEN_REVIEW);
        let now = project.opened_at;
        let mut tasks = Self {
            project,
            states: BTreeMap::new(),
            now,
        };
        for task_number in task_numbers {
            tasks.create(*task_number);
            tasks.handle(
                *task_number,
                TaskCommand::RecordCopyScript {
                    script: CopyScript::Setup,
                    exit_code: Some(0),
                    timed_out: false,
                },
            );
        }
        tasks
    }

    fn create(&mut self, task_number: u64) {
        let creation = TaskState::creation(
            NewTask {
                number: task_number,
                title: format!("Задача {task_number}"),
                existing_branch: None,
                continuation: None,
            },
            &self.project.feature_template,
            &self.project.settings,
            self.now,
        );
        for occurrence in creation {
            self.project.journal.append(occurrence).unwrap();
        }
        let state = TaskState::fold(task_number, &self.events()).unwrap();
        self.states.insert(task_number, state);
    }

    fn events(&self) -> Vec<Event> {
        self.project.journal.read_after(0).unwrap()
    }

    fn handle(&mut self, task_number: u64, command: TaskCommand) -> Vec<Event> {
        self.now += SignedDuration::from_secs(SECONDS_BETWEEN_EVENTS);
        let occurrences = self.states[&task_number]
            .decide(command, self.now, StartOfWork::Allowed)
            .unwrap();
        let mut recorded = Vec::new();
        for occurrence in occurrences {
            let event = self.project.journal.append(occurrence).unwrap();
            for state in self.states.values_mut() {
                state.apply(&event);
            }
            recorded.push(event);
        }
        recorded
    }

    fn open_session(&mut self, task_number: u64, role: &str, agent: &str) {
        self.handle(
            task_number,
            TaskCommand::RecordSessionOpened {
                role: role.to_owned(),
                agent: agent.to_owned(),
                model: None,
                session: format!("session-{task_number}-{role}"),
            },
        );
    }

    fn start_the_due_turn(&mut self, task_number: u64) -> u64 {
        let effects = self.states[&task_number].pending_effects();
        let [Effect::StartTurn { turn, .. }] = effects[..] else {
            panic!("task {task_number} has no turn due: {effects:?}");
        };
        self.handle(task_number, TaskCommand::RecordTurnStarted { turn });
        turn
    }

    fn end_turn(&mut self, task_number: u64, turn: u64) {
        self.handle(
            task_number,
            TaskCommand::RecordTurnEnded {
                turn,
                stop_reason: "end_turn".to_owned(),
                usage: None,
            },
        );
    }

    fn run_a_turn_without_a_signal(&mut self, task_number: u64) {
        let turn = self.start_the_due_turn(task_number);
        self.end_turn(task_number, turn);
    }

    fn run_a_turn_with_the_ready_signal(&mut self, task_number: u64) {
        let turn = self.start_the_due_turn(task_number);
        self.handle(
            task_number,
            TaskCommand::SignalReady(ReadySignal::FromAgent { turn }),
        );
        self.end_turn(task_number, turn);
    }

    fn finish_the_gate(&mut self, task_number: u64, passed: bool) -> Vec<Event> {
        let effects = self.states[&task_number].pending_effects();
        let [Effect::RunGate { attempt, .. }] = effects[..] else {
            panic!("task {task_number} has no gate due: {effects:?}");
        };
        self.handle(
            task_number,
            TaskCommand::RecordGateFinished { attempt, passed },
        )
    }

    fn pass_the_review_at_once(&mut self, task_number: u64) {
        self.open_session(task_number, "review", "codex");
        self.run_a_turn_with_the_ready_signal(task_number);
        self.finish_the_gate(task_number, true);
    }
}

fn journal_of_three_tasks() -> TasksInJournal {
    let mut tasks = TasksInJournal::with_prepared_copies(&[
        SMOOTH_TASK,
        TASK_STOPPED_AT_THE_CEILING,
        TASK_RETURNED_BY_THE_REVIEW,
    ]);
    tasks.open_session(SMOOTH_TASK, "implement", "claude");
    tasks.handle(SMOOTH_TASK, TaskCommand::RecordToolsConnected);
    tasks.open_session(TASK_STOPPED_AT_THE_CEILING, "implement", "codex");
    tasks.open_session(TASK_RETURNED_BY_THE_REVIEW, "implement", "claude");

    tasks.run_a_turn_without_a_signal(SMOOTH_TASK);
    tasks.run_a_turn_with_the_ready_signal(TASK_STOPPED_AT_THE_CEILING);
    tasks.finish_the_gate(TASK_STOPPED_AT_THE_CEILING, false);
    tasks.run_a_turn_with_the_ready_signal(SMOOTH_TASK);
    tasks.finish_the_gate(SMOOTH_TASK, true);

    tasks.run_a_turn_with_the_ready_signal(TASK_RETURNED_BY_THE_REVIEW);
    tasks.finish_the_gate(TASK_RETURNED_BY_THE_REVIEW, false);
    tasks.run_a_turn_with_the_ready_signal(TASK_STOPPED_AT_THE_CEILING);
    let second_red_gate = tasks.finish_the_gate(TASK_STOPPED_AT_THE_CEILING, false);
    tasks.handle(
        TASK_STOPPED_AT_THE_CEILING,
        TaskCommand::AnswerAttention {
            attention: second_red_gate[1].sequence_number,
            answer: AttentionAnswer::option(DecisionOption::CONTINUE),
        },
    );
    tasks.run_a_turn_with_the_ready_signal(TASK_STOPPED_AT_THE_CEILING);
    tasks.finish_the_gate(TASK_STOPPED_AT_THE_CEILING, true);
    tasks.run_a_turn_with_the_ready_signal(TASK_RETURNED_BY_THE_REVIEW);
    tasks.finish_the_gate(TASK_RETURNED_BY_THE_REVIEW, true);

    tasks.pass_the_review_at_once(SMOOTH_TASK);
    tasks.handle(SMOOTH_TASK, TaskCommand::ApproveStep);

    tasks.open_session(TASK_STOPPED_AT_THE_CEILING, "review", "codex");
    tasks.run_a_turn_with_the_ready_signal(TASK_STOPPED_AT_THE_CEILING);
    tasks.finish_the_gate(TASK_STOPPED_AT_THE_CEILING, false);
    tasks.run_a_turn_with_the_ready_signal(TASK_STOPPED_AT_THE_CEILING);
    tasks.finish_the_gate(TASK_STOPPED_AT_THE_CEILING, true);
    tasks.handle(TASK_STOPPED_AT_THE_CEILING, TaskCommand::ApproveStep);

    tasks.pass_the_review_at_once(TASK_RETURNED_BY_THE_REVIEW);
    tasks.handle(TASK_RETURNED_BY_THE_REVIEW, TaskCommand::RejectStep);
    tasks.open_session(TASK_RETURNED_BY_THE_REVIEW, "implement", "claude");
    tasks.run_a_turn_with_the_ready_signal(TASK_RETURNED_BY_THE_REVIEW);
    tasks.finish_the_gate(TASK_RETURNED_BY_THE_REVIEW, true);
    tasks.pass_the_review_at_once(TASK_RETURNED_BY_THE_REVIEW);
    tasks.handle(TASK_RETURNED_BY_THE_REVIEW, TaskCommand::ApproveStep);
    tasks
}

fn agent_in_role(agent: &str, role: &str) -> AgentInRole {
    AgentInRole {
        agent: agent.to_owned(),
        role: role.to_owned(),
    }
}

#[test]
fn statistics_of_three_tasks_match_the_count_made_by_hand() {
    let tasks = journal_of_three_tasks();

    let statistics = GateStatistics::fold(&tasks.events());

    assert_eq!(
        statistics.tally("claude", "implement"),
        GateTally {
            visits: 3,
            passed_first_attempt: 2,
            attempts: 4,
            turns: 5,
            ceiling_stops: 0,
        }
    );
    assert_eq!(
        statistics.tally("codex", "implement"),
        GateTally {
            visits: 1,
            passed_first_attempt: 0,
            attempts: 3,
            turns: 3,
            ceiling_stops: 1,
        }
    );
    assert_eq!(
        statistics.tally("codex", "review"),
        GateTally {
            visits: 4,
            passed_first_attempt: 3,
            attempts: 5,
            turns: 5,
            ceiling_stops: 0,
        }
    );
}

#[test]
fn statistics_list_only_the_pairs_that_worked() {
    let tasks = journal_of_three_tasks();

    let statistics = GateStatistics::fold(&tasks.events());

    let pairs: Vec<&AgentInRole> = statistics.tallies().map(|(pair, _)| pair).collect();
    assert_eq!(
        pairs,
        [
            &agent_in_role("claude", "implement"),
            &agent_in_role("codex", "implement"),
            &agent_in_role("codex", "review"),
        ]
    );
    assert_eq!(statistics.tally("claude", "review"), GateTally::default());
}

#[test]
fn statistics_built_event_by_event_equal_the_fold_of_the_journal() {
    let tasks = journal_of_three_tasks();
    let mut built_event_by_event = GateStatistics::default();

    for event in &tasks.events() {
        built_event_by_event.apply(event);
    }

    assert_eq!(built_event_by_event, GateStatistics::fold(&tasks.events()));
}

#[test]
fn gate_result_that_came_too_late_is_not_counted() {
    let mut tasks = journal_of_three_tasks();
    let statistics_before = GateStatistics::fold(&tasks.events());

    let late_result = tasks.handle(
        TASK_STOPPED_AT_THE_CEILING,
        TaskCommand::RecordGateFinished {
            attempt: 1,
            passed: false,
        },
    );

    assert_eq!(late_result[0].occurrence.step, None);
    assert_eq!(GateStatistics::fold(&tasks.events()), statistics_before);
}

#[test]
fn visit_whose_gate_never_finished_counts_only_its_turns() {
    let mut task = TaskInJournal::created_from(IMPLEMENT_THEN_REVIEW);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    let turn = task.start_the_due_turn();
    task.end_turn(turn);

    let statistics = GateStatistics::fold(&task.events());

    assert_eq!(
        statistics.tally("claude", "implement"),
        GateTally {
            visits: 0,
            passed_first_attempt: 0,
            attempts: 0,
            turns: 1,
            ceiling_stops: 0,
        }
    );
}
