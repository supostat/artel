#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::fs;

use artel_proto::{Event, EventKind};
use daemon_stage::git;
use task_console::{TASK, arteld, lines_of_the_branch_with_commits, printed_by};
use task_stage::{SCRIPTED_AGENT, TaskStage, events_named, name_of};

const GATE_WITH_A_WRONG_FILE_NAME: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["grep cursor features.txt"]
base_gate = false
max_attempts = 2

[[step]]
id = "review"
instruction = "Review the feature."

[[step]]
id = "docs"
instruction = "Describe the feature in README.md."
"#;

const STEP_ADDED_TO_THE_PLAN: &str = r#"
[[step]]
id = "changelog"
instruction = "changelog.md"
gate = ["test -s CHANGELOG.md"]
"#;

const COURSE_OF_THE_TASK: [&str; 38] = [
    "turn_started implement",
    "turn_ended implement",
    "gate_finished implement: attempt 1 is red",
    "turn_started implement",
    "turn_ended implement",
    "gate_finished implement: attempt 2 is red",
    "steps_changed implement",
    "gate_finished implement: attempt 3 is green",
    "step_passed implement",
    "turn_started review",
    "step_leave_requested review",
    "turn_ended review",
    "step_skipped review",
    "turn_started docs",
    "task_paused docs",
    "steps_changed docs",
    "turn_ended docs",
    "step_passed docs",
    "task_resumed changelog",
    "turn_started changelog",
    "step_leave_requested changelog",
    "turn_ended changelog",
    "step_returned changelog",
    "turn_started implement",
    "turn_ended implement",
    "gate_finished implement: attempt 1 is green",
    "step_passed implement",
    "turn_started review",
    "turn_ended review",
    "step_passed review",
    "turn_started docs",
    "turn_ended docs",
    "step_passed docs",
    "turn_started changelog",
    "turn_ended changelog",
    "gate_finished changelog: attempt 1 is green",
    "step_passed changelog",
    "task_closed",
];

const KINDS_OF_THE_COURSE: [&str; 11] = [
    "turn_started",
    "turn_ended",
    "step_passed",
    "step_leave_requested",
    "step_skipped",
    "step_returned",
    "steps_changed",
    "task_paused",
    "task_resumed",
    "gate_finished",
    "task_closed",
];

fn course_of(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter(|event| KINDS_OF_THE_COURSE.contains(&name_of(event).as_str()))
        .map(|event| {
            let name = name_of(event);
            let Some(step) = &event.occurrence.step else {
                return name;
            };
            match event.occurrence.kind {
                EventKind::GateFinished { passed } => format!(
                    "{name} {step}: attempt {} is {}",
                    event.occurrence.attempt.unwrap(),
                    if passed { "green" } else { "red" }
                ),
                _ => format!("{name} {step}"),
            }
        })
        .collect()
}

fn step_lines(stage: &TaskStage) -> Vec<String> {
    printed_by(stage, &["task", "show", TASK])
        .lines()
        .filter(|line| line.starts_with("step\t"))
        .map(str::to_owned)
        .collect()
}

fn change_the_steps(stage: &TaskStage, change: impl Fn(&str) -> String) {
    let plan = printed_by(stage, &["task", "steps", TASK]);
    fs::write(stage.root().join("plans/plan.toml"), change(&plan)).unwrap();
    printed_by(stage, &["task", "steps", TASK, "--from", "plans/plan.toml"]);
}

fn wait_for_the_tool_call(stage: &TaskStage, turn: u64) {
    stage.events_when(&format!("a tool call of turn {turn}"), |events| {
        events
            .iter()
            .any(|event| name_of(event) == "tool_call" && event.occurrence.turn == Some(turn))
    });
}

#[test]
fn task_is_corrected_step_by_step_from_the_terminal_and_reaches_its_end() {
    let mut stage = TaskStage::with_one_agent(arteld(), "step-intervention");
    stage.write_workflow("feature", GATE_WITH_A_WRONG_FILE_NAME);
    let template = stage
        .stage
        .data_directory()
        .join("workflows")
        .join("feature.toml");
    let template_before_the_task = fs::read_to_string(&template).unwrap();
    let main_before_the_task = git(&stage.repository(), &["rev-parse", "main"]);
    let plans = stage.root().join("plans");
    fs::create_dir(&plans).unwrap();
    fs::write(
        plans.join("changelog.md"),
        "Add the feature to CHANGELOG.md.\n",
    )
    .unwrap();
    printed_by(
        &stage,
        &["project", "add", "web", "web-repository", "--no-check"],
    );
    printed_by(
        &stage,
        &["task", "create", "web", "feature", "Add the cursor"],
    );

    stage.events_with_attention(1, "attempt_ceiling");
    change_the_steps(&stage, |plan| plan.replace("features.txt", "feature.txt"));
    printed_by(&stage, &["task", "signal-ready", TASK]);
    wait_for_the_tool_call(&stage, 3);
    let waiting_after_the_green_gate = printed_by(&stage, &["attention", "list"]);

    printed_by(&stage, &["task", "skip", TASK]);
    wait_for_the_tool_call(&stage, 4);
    let paused = printed_by(&stage, &["task", "pause", TASK]);
    change_the_steps(&stage, |plan| format!("{plan}{STEP_ADDED_TO_THE_PLAN}"));
    fs::write(stage.copy_directory().join("turn-may-end"), "").unwrap();
    stage.events_with(4, "step_entered");
    let steps_before_the_restart = printed_by(&stage, &["task", "steps", TASK]);
    stage.stop_daemon();
    stage.start_daemon_again();
    let listed_after_the_restart = printed_by(&stage, &["task", "list"]);
    let steps_after_the_restart = printed_by(&stage, &["task", "steps", TASK]);
    let step_lines_on_pause = step_lines(&stage);

    printed_by(&stage, &["task", "resume", TASK]);
    wait_for_the_tool_call(&stage, 5);
    let answer_before_the_turn_is_interrupted = printed_by(
        &stage,
        &[
            "task",
            "return",
            TASK,
            "implement",
            "--remark",
            "Name the subscriber next to the cursor",
        ],
    );
    let events = stage.events_with(1, "task_closed");
    let shown = printed_by(&stage, &["task", "show", TASK]);
    let waiting_for_the_human = printed_by(&stage, &["attention", "list"]);

    assert_eq!(waiting_after_the_green_gate, "");
    assert_eq!(paused, "web/1\ton step docs, paused\tAdd the cursor\n");
    assert_eq!(
        listed_after_the_restart,
        "web/1\ton step changelog, paused\tAdd the cursor\n"
    );
    assert_eq!(steps_after_the_restart, steps_before_the_restart);
    assert_eq!(
        step_lines_on_pause,
        [
            "step\timplement\tpassed\tauto\trole implement\t\
             gate passed on attempt 3: grep cursor feature.txt",
            "step\treview\tskipped\tauto\trole implement\tno gate",
            "step\tdocs\tpassed\tauto\trole implement\tno gate",
            "step\tchangelog\tcurrent\tauto\trole implement\tgate not_run: test -s CHANGELOG.md",
        ]
    );
    assert_eq!(
        answer_before_the_turn_is_interrupted,
        "web/1\ton step changelog\tAdd the cursor\n"
    );
    assert_eq!(course_of(&events), COURSE_OF_THE_TASK);
    assert_eq!(events_named(&events, "session_loaded").len(), 1);
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 9);
    assert_eq!(waiting_for_the_human, "");
    assert_eq!(
        shown,
        format!(
            "web/1\tAdd the cursor\n\
             workflow\tfeature\n\
             state\tdone\n\
             turns\t9\n\
             copy\t{}\tbranch task/1-add-the-cursor\tbase {main_before_the_task}\n\
             {}\
             step\timplement\tpassed\tauto\trole implement\t\
             gate passed on attempt 1: grep cursor feature.txt\n\
             step\treview\tpassed\tauto\trole implement\tno gate\n\
             step\tdocs\tpassed\tauto\trole implement\tno gate\n\
             step\tchangelog\tpassed\tauto\trole implement\t\
             gate passed on attempt 1: test -s CHANGELOG.md\n",
            stage.copy_directory().display(),
            lines_of_the_branch_with_commits(
                &stage,
                &[
                    "Add the cursor",
                    "Describe the cursor",
                    "Name the subscriber",
                    "Add the cursor to the changelog",
                ]
            )
        )
    );
    assert_eq!(
        fs::read_to_string(&template).unwrap(),
        template_before_the_task
    );
}
