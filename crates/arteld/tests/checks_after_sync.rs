mod daemon_stage;
mod task_client;
mod task_stage;

use artel_proto::{ChosenAnswer, Event, EventKind, SyncMethod, TaskOutcome};
use daemon_stage::git;
use task_client::{client_with_the_project, created_task, only_attention_item, soon};
use task_stage::{TaskStage, events_named, name_of};

const BRANCH_OF_THE_TASK: &str = "task/1-add-the-cursor";
const PROTECTED_AND_COUNTED_TESTS: &str =
    "[gate]\nprotect = [\"tests/**\"]\ncount = \"ls tests | wc -l\"\n";
const PROTECTED_TESTS: &str = "[gate]\nprotect = [\"tests/**\"]\n";

const STEP_WITH_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["test -f feature.txt"]
base_gate = false
"#;

const STEP_WITHOUT_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const EVENTS_AROUND_A_CHECK: [&str; 7] = [
    "check_finished",
    "branch_checked",
    "branch_sync_finished",
    "gate_finished",
    "step_checked",
    "attention_raised",
    "task_closed",
];

fn stage_with_two_tests(scenario: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.commit_into_repository("tests/login.txt", "strict\n");
    stage.commit_into_repository("tests/logout.txt", "strict\n");
    stage
}

fn write_config_where_main_moves(stage: &TaskStage, settings: &str, commits_to_main: &[String]) {
    stage.write_project_config(&format!(
        "{settings}\n[worktree]\nsetup = {commits_to_main:?}\n"
    ));
}

fn removal_in_main(stage: &TaskStage, file: &str) -> String {
    format!(
        "cd '{}' && git rm --quiet {file} && \
         git -c user.name=Human -c user.email=human@example.com \
         commit --quiet --message 'Remove {file}'",
        stage.repository().display()
    )
}

fn order_around_the_checks(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .map(name_of)
        .filter(|name| EVENTS_AROUND_A_CHECK.contains(&name.as_str()))
        .collect()
}

fn numbers_of_tests(events: &[Event]) -> Vec<Option<u64>> {
    events
        .iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::CheckCommandFinished { tests, .. } => Some(tests),
            _ => None,
        })
        .collect()
}

fn files_found_by_the_checks(events: &[Event]) -> Vec<Vec<String>> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::StepChecked {
                protected_files, ..
            } => Some(protected_files.clone()),
            _ => None,
        })
        .collect()
}

fn outcome_of_the_task(events: &[Event]) -> Option<TaskOutcome> {
    events.iter().find_map(|event| match event.occurrence.kind {
        EventKind::TaskClosed { outcome, .. } => Some(outcome),
        _ => None,
    })
}

fn files_of_the_branch(stage: &TaskStage) -> String {
    git(
        &stage.repository(),
        &["ls-tree", "-r", "--name-only", BRANCH_OF_THE_TASK, "tests/"],
    )
}

#[tokio::test]
async fn protected_file_and_removed_test_of_main_raise_no_question() {
    for method in [SyncMethod::Rebase, SyncMethod::Merge] {
        let stage = stage_with_two_tests("work-committed-at-once");
        stage.write_workflow("feature", STEP_WITH_A_GATE);
        let commits_to_main = [
            stage.shell_command_committing_into_repository("tests/login.txt", "stricter"),
            removal_in_main(&stage, "tests/logout.txt"),
        ];
        let sync = match method {
            SyncMethod::Rebase => "sync = \"rebase\"",
            SyncMethod::Merge => "sync = \"merge\"",
        };
        write_config_where_main_moves(
            &stage,
            &format!("{sync}\n{PROTECTED_AND_COUNTED_TESTS}"),
            &commits_to_main,
        );
        let mut client = client_with_the_project(&stage).await;

        created_task(&mut client, "feature").await;
        let events = stage.events_with(1, "task_closed");

        assert_eq!(
            order_around_the_checks(&events),
            [
                "check_finished",
                "branch_checked",
                "check_finished",
                "branch_sync_finished",
                "check_finished",
                "branch_checked",
                "gate_finished",
                "check_finished",
                "step_checked",
                "task_closed",
            ],
            "{method:?}"
        );
        assert_eq!(
            numbers_of_tests(&events),
            [Some(2), Some(2), Some(1), Some(1)],
            "{method:?}"
        );
        assert_eq!(
            files_found_by_the_checks(&events),
            [Vec::<String>::new()],
            "{method:?}"
        );
        assert_eq!(
            outcome_of_the_task(&events),
            Some(TaskOutcome::Done),
            "{method:?}"
        );
        assert_eq!(files_of_the_branch(&stage), "tests/login.txt", "{method:?}");
    }
}

#[tokio::test]
async fn protected_file_that_came_with_a_merge_of_the_agent_raises_no_question() {
    let stage = stage_with_two_tests("main-merged-by-the-agent");
    stage.write_workflow("feature", STEP_WITH_A_GATE);
    let commits_to_main = [
        stage.shell_command_committing_into_repository("tests/login.txt", "stricter"),
        stage.shell_command_committing_into_repository("tests/session.txt", "strict"),
    ];
    write_config_where_main_moves(&stage, PROTECTED_AND_COUNTED_TESTS, &commits_to_main);
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with(1, "task_closed");

    assert!(events_named(&events, "branch_sync_started").is_empty());
    assert!(events_named(&events, "attention_raised").is_empty());
    assert_eq!(files_found_by_the_checks(&events), [Vec::<String>::new()]);
    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
}

#[tokio::test]
async fn protected_file_of_the_agent_is_named_without_those_of_main() {
    let stage = stage_with_two_tests("protected-file-edits");
    stage.write_workflow("feature", STEP_WITHOUT_A_GATE);
    let commits_to_main =
        [stage.shell_command_committing_into_repository("tests/logout.txt", "stricter")];
    write_config_where_main_moves(&stage, PROTECTED_TESTS, &commits_to_main);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");

    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with_attention(1, "gate_protection");
    let stop = only_attention_item(&mut client).await;

    assert_eq!(events_named(&events, "branch_sync_finished").len(), 1);
    assert_eq!(
        stop.question,
        "Protected files changed: tests/login.txt. Accept this and pass step `implement`?"
    );
}

#[tokio::test]
async fn test_lost_after_a_conflict_stops_the_step_and_the_question_names_the_sync() {
    let stage = stage_with_two_tests("conflict-with-main");
    let main_has_moved = stage.root().join("main-has-moved");
    let first_run_moves_main_and_fails = format!(
        "test -f '{marker}' || {{ touch '{marker}'; ({conflict}); ({removal}); false; }}",
        marker = main_has_moved.display(),
        conflict = stage.shell_command_committing_into_repository("feature.txt", "feed"),
        removal = removal_in_main(&stage, "tests/logout.txt"),
    );
    stage.write_workflow(
        "feature",
        &format!(
            "[[step]]\nid = \"implement\"\ninstruction = \"Implement the feature.\"\n\
             gate = [{first_run_moves_main_and_fails:?}]\nbase_gate = false\nmax_attempts = 2\n"
        ),
    );
    stage.write_project_config(PROTECTED_AND_COUNTED_TESTS);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "gate_protection");
    let stop = only_attention_item(&mut client).await;

    soon(client.answer_attention(
        &task,
        stop.number,
        ChosenAnswer::Option("accept".to_owned()),
    ))
    .await
    .unwrap();
    let events = stage.events_with(1, "task_closed");

    assert_eq!(
        stop.question,
        "The number of tests went down: 2 before, 1 now. \
         The tests were not counted right after a sync with the main branch, \
         so its changes may be the cause. \
         Accept this and pass step `implement`?"
    );
    assert_eq!(files_found_by_the_checks(&events)[0], Vec::<String>::new());
    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
}
