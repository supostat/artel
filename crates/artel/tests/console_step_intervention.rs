#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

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
