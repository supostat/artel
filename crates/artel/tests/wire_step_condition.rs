#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use artel_proto::{CheckKind, Event, EventKind};
use daemon_stage::git;
use task_console::{
    TASK, answer, arteld, lines_of_the_branch_with_commits, number_of_the_last_attention,
    printed_by,
};
use task_stage::{SCRIPTED_AGENT, TaskStage, name_of};

const STEPS_WITH_CONDITIONS: &str = r#"
[[step]]
id = "migrate"
instruction = "Write the migrations anew."
when = ["test -d migrations"]

[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["test -f feature.txt"]
base_gate = false

[[step]]
id = "test-migrations"
instruction = "Test the migrations."
when = ["test -d migrations"]

[[step]]
id = "changelog"
instruction = "Describe the feature in CHANGELOG.md."
when = ["test -f feature.txt", "needs-changelog feature.txt"]

[[step]]
id = "publish"
instruction = "Publish the feature."
gate = ["false"]
base_gate = false
when = ["test -f publish.toml"]
"#;

const COURSE_OF_THE_TASK: [&str; 21] = [
    "check_finished migrate: not passed",
    "step_skipped migrate: test -d migrations",
    "turn_started implement",
    "turn_ended implement",
    "step_passed implement",
    "check_finished test-migrations: passed",
    "turn_started test-migrations",
    "turn_ended test-migrations",
    "step_passed test-migrations",
    "check_finished changelog: not passed",
    "attention_raised changelog",
    "attention_resolved changelog",
    "check_finished changelog: not passed",
    "attention_raised changelog",
    "attention_resolved changelog",
    "turn_started changelog",
    "turn_ended changelog",
    "step_passed changelog",
    "check_finished publish: not passed",
    "step_skipped publish: test -f publish.toml",
    "task_closed",
];

const KINDS_OF_THE_COURSE: [&str; 6] = [
    "turn_started",
    "turn_ended",
    "step_passed",
    "attention_raised",
    "attention_resolved",
    "task_closed",
];

fn course_of(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| {
            let name = name_of(event);
            let step = event.occurrence.step.as_deref();
            match (&event.occurrence.kind, step) {
                (
                    EventKind::CheckFinished {
                        check: CheckKind::Condition,
                        passed,
                    },
                    Some(step),
                ) => {
                    let result = if *passed { "passed" } else { "not passed" };
                    Some(format!("{name} {step}: {result}"))
                }
                (
                    EventKind::StepSkipped {
                        unmet_condition: Some(command),
                    },
                    Some(step),
                ) => Some(format!("{name} {step}: {command}")),
                _ if !KINDS_OF_THE_COURSE.contains(&name.as_str()) => None,
                (_, Some(step)) => Some(format!("{name} {step}")),
                (_, None) => Some(name),
            }
        })
        .collect()
}

fn answer_the_question_number(stage: &TaskStage, count: usize, option: &str) -> String {
    let events = stage.events_with_attention(count, "condition_unknown");
    let question = printed_by(stage, &["attention", "list"]);
    answer(
        stage,
        number_of_the_last_attention(&events, "condition_unknown"),
        option,
    );
    question
}

#[test]
fn steps_run_or_are_skipped_by_their_conditions_until_the_task_is_done() {
    let stage = TaskStage::with_one_agent(arteld(), "step-condition");
    stage.write_workflow("feature", STEPS_WITH_CONDITIONS);
    let main_before_the_task = git(&stage.repository(), &["rev-parse", "main"]);
    printed_by(
        &stage,
        &["project", "add", "web", "web-repository", "--no-check"],
    );
    printed_by(
        &stage,
        &["task", "create", "web", "feature", "Add the cursor"],
    );

    let first_question = answer_the_question_number(&stage, 1, "retry");
    let second_question = answer_the_question_number(&stage, 2, "continue");
    let events = stage.events_with(1, "task_closed");
    let shown = printed_by(&stage, &["task", "show", TASK]);
    let waiting_for_the_human = printed_by(&stage, &["attention", "list"]);

    for question in [&first_question, &second_question] {
        assert!(
            question.contains(
                "It is unknown whether the condition of step `changelog` is met: \
                 `needs-changelog feature.txt` exited with code 127."
            ) && question.contains("not found"),
            "{question}"
        );
    }
    assert_eq!(course_of(&events), COURSE_OF_THE_TASK);
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 3);
    assert_eq!(waiting_for_the_human, "");
    assert_eq!(git(&stage.copy_directory(), &["status", "--porcelain"]), "");
    assert_eq!(
        shown,
        format!(
            "web/1\tAdd the cursor\n\
             workflow\tfeature\n\
             state\tdone\n\
             turns\t3\n\
             copy\t{}\tbranch task/1-add-the-cursor\tbase {main_before_the_task}\n\
             {}\
             step\tmigrate\tskipped\tauto\trole implement\tno gate\t\
             condition not_met: test -d migrations\n\
             step\timplement\tpassed\tauto\trole implement\t\
             gate passed on attempt 1: test -f feature.txt\n\
             step\ttest-migrations\tpassed\tauto\trole implement\tno gate\t\
             condition met: test -d migrations\n\
             step\tchangelog\tpassed\tauto\trole implement\tno gate\t\
             condition unknown: needs-changelog feature.txt\n\
             step\tpublish\tskipped\tauto\trole implement\tgate not_run: false\t\
             condition not_met: test -f publish.toml\n",
            stage.copy_directory().display(),
            lines_of_the_branch_with_commits(
                &stage,
                &[
                    "Add the cursor",
                    "Test the migration",
                    "Add the cursor to the changelog",
                ]
            )
        )
    );
}
