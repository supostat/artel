#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::fs;

use task_console::{TASK, answer, artel, arteld, number_of_the_last_attention, printed_by};
use task_stage::{SCRIPTED_AGENT, TaskStage, name_of, names_of, wait_until};

const PLAN_IMPLEMENT_REVIEW: &str = r#"
[[step]]
id = "plan"
instruction = "Write the plan."

[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["test -f feature.txt"]
base_gate = false

[[step]]
id = "review"
instruction = "Review the feature."
"#;

const ONLY_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["false"]
base_gate = false
"#;

const STEPS_WITH_CONDITIONS: &str = r#"
[[step]]
id = "migrate"
instruction = "Write the migration."
when = ["true", "test -d migrations"]

[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["true"]
base_gate = false
when = ["true"]

[[step]]
id = "document"
instruction = "Document the feature."
when = ["test -d docs", "test -d site"]

[[step]]
id = "review"
instruction = "Review the feature."
"#;

fn stage_with_a_task(scenario: &str, steps: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(arteld(), scenario);
    stage.write_workflow("feature", steps);
    printed_by(
        &stage,
        &["project", "add", "web", "web-repository", "--no-check"],
    );
    printed_by(
        &stage,
        &["task", "create", "web", "feature", "Add the cursor"],
    );
    stage
}

fn stage_with_the_plan_skipped() -> TaskStage {
    let stage = stage_with_a_task("left-steps", PLAN_IMPLEMENT_REVIEW);
    stage.events_when("a tool call of the first turn", |events| {
        events.iter().any(|event| name_of(event) == "tool_call")
    });
    printed_by(&stage, &["task", "skip", TASK]);
    stage.events_with_attention(1, "no_ready_signal");
    stage
}

fn step_lines(stage: &TaskStage) -> Vec<String> {
    printed_by(stage, &["task", "show", TASK])
        .lines()
        .filter(|line| line.starts_with("step\t"))
        .map(str::to_owned)
        .collect()
}

fn state_line(stage: &TaskStage) -> String {
    printed_by(stage, &["task", "show", TASK])
        .lines()
        .find(|line| line.starts_with("state\t"))
        .expect("a shown task has a state")
        .to_owned()
}

fn refusal(stage: &TaskStage, arguments: &[&str]) -> String {
    let refused = artel(stage, arguments);
    assert_eq!(
        (refused.exit_code, refused.output.as_str()),
        (Some(1), ""),
        "artel {arguments:?} was expected to be refused"
    );
    refused.errors
}

#[test]
fn skipped_step_is_marked_and_the_task_returns_to_it_with_a_remark() {
    let stage = stage_with_the_plan_skipped();

    let steps_after_the_skip = step_lines(&stage);
    let returned = printed_by(
        &stage,
        &[
            "task",
            "return",
            TASK,
            "plan",
            "--remark",
            "Plan it per subscriber",
        ],
    );
    let steps_after_the_return = step_lines(&stage);
    stage.events_with_attention(2, "no_ready_signal");

    assert_eq!(
        steps_after_the_skip,
        [
            "step\tplan\tskipped\tauto\trole implement\tno gate",
            "step\timplement\tcurrent\tauto\trole implement\tgate not_run: test -f feature.txt",
            "step\treview\twaiting\tauto\trole implement\tno gate",
        ]
    );
    assert_eq!(returned, "web/1\ton step plan\tAdd the cursor\n");
    assert_eq!(
        steps_after_the_return,
        [
            "step\tplan\tcurrent\tauto\trole implement\tno gate",
            "step\timplement\twaiting\tauto\trole implement\tgate not_run: test -f feature.txt",
            "step\treview\twaiting\tauto\trole implement\tno gate",
        ]
    );
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 3),
        "The human returned the task from step `implement` to step `plan`.\n\n\
         Remarks:\n\
         1. Plan it per subscriber\n\n\
         Task: Add the cursor\n\n\
         Write the plan."
    );
}

#[test]
fn step_that_cannot_be_left_that_way_is_refused_with_the_reason() {
    let stage = stage_with_the_plan_skipped();

    let return_to_a_later_step = refusal(&stage, &["task", "return", TASK, "review"]);
    let return_to_an_unknown_step = refusal(&stage, &["task", "return", TASK, "design"]);
    let return_to_no_step = artel(&stage, &["task", "return", TASK]);
    printed_by(&stage, &["task", "abandon", TASK]);
    let skip_of_a_closed_task = refusal(&stage, &["task", "skip", TASK]);
    let return_of_a_closed_task = refusal(&stage, &["task", "return", TASK, "plan"]);

    assert_eq!(
        return_to_a_later_step,
        "artel: arteld refused: task 1 cannot return to step `review`, \
         only to one of these: `plan`, `implement`\n"
    );
    assert_eq!(
        return_to_an_unknown_step,
        "artel: arteld refused: task 1 cannot return to step `design`, \
         only to one of these: `plan`, `implement`\n"
    );
    assert_eq!(return_to_no_step.exit_code, Some(2));
    assert!(
        return_to_no_step.errors.contains("<STEP>"),
        "{}",
        return_to_no_step.errors
    );
    assert_eq!(
        skip_of_a_closed_task,
        "artel: arteld refused: task 1 is closed\n"
    );
    assert_eq!(return_of_a_closed_task, skip_of_a_closed_task);
}

#[test]
fn skip_of_the_last_step_asks_about_uncommitted_files_and_closes_the_task() {
    let stage = stage_with_a_task("unfinished-work", ONLY_STEP);
    let uncommitted_notes = stage.copy_directory().join("notes.txt");
    wait_until("the agent to leave its notes", || {
        uncommitted_notes.exists()
    });

    printed_by(&stage, &["task", "skip", TASK]);
    let events = stage.events_with_attention(1, "branch_not_ready");
    let unready_branch = number_of_the_last_attention(&events, "branch_not_ready");
    let question = printed_by(&stage, &["attention", "list"]);
    answer(&stage, unready_branch, "accept");
    let events = stage.events_with(1, "task_closed");
    let listed = printed_by(&stage, &["task", "list"]);

    assert!(
        question.contains("Accept this and skip step `implement`?"),
        "{question}"
    );
    assert_eq!(listed, "web/1\tdone\tAdd the cursor\n");
    assert!(!names_of(&events).contains(&"gate_started".to_owned()));
}

#[test]
fn paused_task_is_marked_in_the_list_and_in_its_own_lines_until_it_is_resumed() {
    let stage = stage_with_the_plan_skipped();

    let resume_before_the_pause = refusal(&stage, &["task", "resume", TASK]);
    let paused = printed_by(&stage, &["task", "pause", TASK]);
    let second_pause = refusal(&stage, &["task", "pause", TASK]);
    let listed_on_pause = printed_by(&stage, &["task", "list"]);
    let state_on_pause = state_line(&stage);
    let resumed = printed_by(&stage, &["task", "resume", TASK]);
    let state_after_the_pause = state_line(&stage);

    assert_eq!(
        resume_before_the_pause,
        "artel: arteld refused: task 1 is not paused\n"
    );
    assert_eq!(paused, "web/1\ton step implement, paused\tAdd the cursor\n");
    assert_eq!(
        second_pause,
        "artel: arteld refused: task 1 is paused already\n"
    );
    assert_eq!(listed_on_pause, paused);
    assert_eq!(state_on_pause, "state\ton step implement, paused");
    assert_eq!(resumed, "web/1\ton step implement\tAdd the cursor\n");
    assert_eq!(state_after_the_pause, "state\ton step implement");
}

#[test]
fn last_step_skipped_on_pause_is_named_as_skipped_after_resume_until_the_task_closes() {
    let stage = stage_with_a_task("three_turns", ONLY_STEP);
    stage.events_with_attention(1, "no_ready_signal");
    printed_by(&stage, &["task", "pause", TASK]);

    let skipped = printed_by(&stage, &["task", "skip", TASK]);
    let listed_on_pause = printed_by(&stage, &["task", "list"]);
    let state_on_pause = state_line(&stage);
    printed_by(&stage, &["task", "resume", TASK]);
    stage.events_with(1, "task_closed");
    let listed_after_the_pause = printed_by(&stage, &["task", "list"]);

    assert_eq!(
        skipped,
        "web/1\ton step implement, paused, skipped after resume\tAdd the cursor\n"
    );
    assert_eq!(listed_on_pause, skipped);
    assert_eq!(
        state_on_pause,
        "state\ton step implement, paused, skipped after resume"
    );
    assert_eq!(listed_after_the_pause, "web/1\tdone\tAdd the cursor\n");
}

#[test]
fn printed_steps_are_a_file_that_is_taken_back_with_changes() {
    let stage = stage_with_the_plan_skipped();
    let directory = stage.root().join("plans");
    fs::create_dir(&directory).unwrap();
    fs::write(directory.join("docs.md"), "Write the docs.\n").unwrap();
    let take_back = |plan: &str| {
        fs::write(directory.join("plan.toml"), plan).unwrap();
        printed_by(
            &stage,
            &["task", "steps", TASK, "--from", "plans/plan.toml"],
        )
    };

    let printed = printed_by(&stage, &["task", "steps", TASK]);
    let unchanged = take_back(&printed);
    let events_after_the_unchanged_plan = stage.events_of_the_task();
    let changed = take_back(&format!(
        "{}\n[[step]]\nid = \"docs\"\ninstruction = \"docs.md\"\n",
        printed.replace("test -f feature.txt", "test -s feature.txt")
    ));
    let steps_after_the_change = step_lines(&stage);
    let printed_after_the_change = printed_by(&stage, &["task", "steps", TASK]);

    assert!(
        printed.starts_with(
            "# Steps of task web/1. Change them here and pass the file back:\n\
             #   artel task steps web/1 --from <file>\n"
        ),
        "{printed}"
    );
    let states: Vec<&str> = printed
        .lines()
        .zip(printed.lines().skip(1))
        .filter(|(_, next_line)| *next_line == "[[step]]")
        .map(|(line, _)| line)
        .collect();
    assert_eq!(states, ["# skipped", "# current", "# waiting"]);
    assert_eq!(unchanged, "web/1\ton step implement\tAdd the cursor\n");
    assert!(!names_of(&events_after_the_unchanged_plan).contains(&"steps_changed".to_owned()));
    assert_eq!(changed, unchanged);
    assert_eq!(
        steps_after_the_change,
        [
            "step\tplan\tskipped\tauto\trole implement\tno gate",
            "step\timplement\tcurrent\tauto\trole implement\tgate not_run: test -s feature.txt",
            "step\treview\twaiting\tauto\trole implement\tno gate",
            "step\tdocs\twaiting\tauto\trole implement\tno gate",
        ]
    );
    assert!(
        printed_after_the_change.contains("Write the docs."),
        "{printed_after_the_change}"
    );
}

#[test]
fn condition_ends_the_line_of_its_step_and_is_changed_only_after_the_current_one() {
    let stage = stage_with_a_task("three_turns", STEPS_WITH_CONDITIONS);
    stage.events_with_attention(1, "no_ready_signal");
    let plan_file = stage.root().join("plan.toml");

    let steps_before_the_change = step_lines(&stage);
    let printed = printed_by(&stage, &["task", "steps", TASK]);
    fs::write(
        &plan_file,
        printed.replace("when = [\"true\"]", "when = [\"false\"]"),
    )
    .unwrap();
    let changed_current_step = refusal(&stage, &["task", "steps", TASK, "--from", "plan.toml"]);
    fs::write(
        &plan_file,
        printed.replace("[\"test -d docs\", \"test -d site\"]", "[\"exit 3\"]"),
    )
    .unwrap();
    printed_by(&stage, &["task", "steps", TASK, "--from", "plan.toml"]);
    let steps_after_the_change = step_lines(&stage);
    printed_by(&stage, &["task", "signal-ready", TASK]);
    stage.events_with_attention(1, "condition_unknown");
    let steps_at_the_question = step_lines(&stage);

    assert_eq!(
        steps_before_the_change,
        [
            "step\tmigrate\tskipped\tauto\trole implement\tno gate\t\
             condition not_met: test -d migrations",
            "step\timplement\tcurrent\tauto\trole implement\tgate not_run: true\t\
             condition met: true",
            "step\tdocument\twaiting\tauto\trole implement\tno gate\t\
             condition not_checked: test -d docs; test -d site",
            "step\treview\twaiting\tauto\trole implement\tno gate",
        ]
    );
    assert_eq!(printed.matches("when = ").count(), 3, "{printed}");
    assert_eq!(
        changed_current_step,
        "artel: arteld refused: task 1 is on step `implement`: its `when` cannot be \
         changed, only its `gate`, `quick`, `max_attempts` and `timeout`\n"
    );
    assert_eq!(
        steps_after_the_change[2],
        "step\tdocument\twaiting\tauto\trole implement\tno gate\tcondition not_checked: exit 3"
    );
    assert_eq!(
        steps_at_the_question[1..3],
        [
            "step\timplement\tpassed\tauto\trole implement\tgate passed on attempt 1: true\t\
             condition met: true",
            "step\tdocument\tcurrent\tauto\trole implement\tno gate\tcondition unknown: exit 3",
        ]
    );
}

#[test]
fn plan_that_cannot_be_taken_is_refused_with_the_reason() {
    let stage = stage_with_the_plan_skipped();
    let printed = printed_by(&stage, &["task", "steps", TASK]);
    let refusal_of_the_plan = |plan: &str| {
        fs::write(stage.root().join("plan.toml"), plan).unwrap();
        refusal(&stage, &["task", "steps", TASK, "--from", "plan.toml"])
    };

    let absent_file = refusal(&stage, &["task", "steps", TASK, "--from", "absent.toml"]);
    let changed_skipped_step =
        refusal_of_the_plan(&printed.replace("Write the plan.", "Write another plan."));
    let changed_current_step =
        refusal_of_the_plan(&printed.replace("Implement the feature.", "Implement it."));
    let base_gate = refusal_of_the_plan(&format!("{printed}base_gate = false\n"));
    let not_toml = refusal_of_the_plan("revision =\n");
    let steps_after_the_refusals = printed_by(&stage, &["task", "steps", TASK]);

    assert!(
        absent_file.starts_with("artel: file with the steps absent.toml: "),
        "{absent_file}"
    );
    assert_eq!(
        changed_skipped_step,
        "artel: arteld refused: task 1 has left step `plan` behind: \
         its `instruction` cannot be changed\n"
    );
    assert_eq!(
        changed_current_step,
        "artel: arteld refused: task 1 is on step `implement`: its `instruction` cannot be \
         changed, only its `gate`, `quick`, `max_attempts` and `timeout`\n"
    );
    assert!(
        base_gate.contains("the base gate was set when the task was created"),
        "{base_gate}"
    );
    assert!(not_toml.contains("plan.toml"), "{not_toml}");
    assert_eq!(steps_after_the_refusals, printed);
}
