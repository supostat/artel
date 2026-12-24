mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::{
    CheckKind, ChosenAnswer, Event, EventKind, ListedAttention, OperatorClient, TaskAddress,
};
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, only_attention_item, soon,
};
use task_stage::{
    SCRIPTED_AGENT, TaskStage, attentions_raised, events_named, process_is_alive, wait_until,
};

const COUNT_WITH_NOISE: &str = "echo 99 warnings >&2; ls tests | wc -l";

const GATED_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Make the check pass."
gate = ["test -f tests/login.txt"]
max_attempts = 1
"#;

const QUESTION_OF_THE_STOP: &str =
    "The number of tests went down: 2 before, 1 now. Accept this and pass step `implement`?";

fn stage_with_two_tests(count: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "fewer-tests");
    stage.commit_into_repository("tests/login.txt", "strict\n");
    stage.commit_into_repository("tests/logout.txt", "strict\n");
    write_count(&stage, count);
    stage.write_workflow("feature", GATED_STEP);
    stage
}

fn write_count(stage: &TaskStage, count: &str) {
    stage.write_project_config(&format!("[gate]\ncount = {count:?}\n"));
}

fn answer(option: &str) -> ChosenAnswer {
    ChosenAnswer::Option(option.to_owned())
}

async fn task_after_its_ready_signal(stage: &TaskStage) -> (OperatorClient, TaskAddress) {
    let mut client = client_with_the_project(stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    (client, task)
}

fn counts(events: &[Event]) -> Vec<&Event> {
    events
        .iter()
        .filter(|event| {
            matches!(
                event.occurrence.kind,
                EventKind::CheckCommandFinished {
                    check: CheckKind::TestCount,
                    ..
                }
            )
        })
        .collect()
}

fn numbers_of_tests(events: &[Event]) -> Vec<Option<u64>> {
    counts(events)
        .into_iter()
        .map(|event| match event.occurrence.kind {
            EventKind::CheckCommandFinished { tests, .. } => tests,
            _ => None,
        })
        .collect()
}

fn shell_of_the_running_count(stage: &TaskStage) -> u32 {
    let events = stage.events_when("the count to start", |events| {
        count_started(events).is_some()
    });
    count_started(&events).unwrap()
}

fn count_started(events: &[Event]) -> Option<u32> {
    events.iter().find_map(|event| match event.occurrence.kind {
        EventKind::CheckCommandStarted {
            check: CheckKind::TestCount,
            pid,
            ..
        } => Some(pid),
        _ => None,
    })
}

#[tokio::test]
async fn removed_test_stops_the_step_until_the_agent_brings_it_back() {
    let stage = stage_with_two_tests(COUNT_WITH_NOISE);
    let (mut client, task) = task_after_its_ready_signal(&stage).await;
    let events_until_the_stop = stage.events_with_attention(1, "gate_protection");
    let stop = only_attention_item(&mut client).await;

    soon(client.answer_attention(&task, stop.number, answer("reject")))
        .await
        .unwrap();
    stage.events_with_attention(2, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "step_passed");

    assert_eq!(stop.question, QUESTION_OF_THE_STOP);
    assert_eq!(stop.output, None);
    assert!(events_named(&events_until_the_stop, "step_passed").is_empty());
    assert_eq!(numbers_of_tests(&events), [Some(2), Some(1), Some(2)]);
    let first_turn = events_named(&events, "turn_started")[0].sequence_number;
    assert!(counts(&events)[0].sequence_number < first_turn);
    assert!(
        stage
            .prompt_of_turn(SCRIPTED_AGENT, 2)
            .contains("2 before, 1 now")
    );
}

#[tokio::test]
async fn stream_of_errors_goes_to_the_journal_and_not_into_the_number() {
    let stage = stage_with_two_tests("echo 99 >&2; echo 2; echo 98 >&2");
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;

    let events = stage.events_with(1, "turn_started");

    assert_eq!(numbers_of_tests(&events), [Some(2)]);
    assert_eq!(stage.body_text(counts(&events)[0]), "2\n99\n98\n");
}

async fn question_about(count: &str) -> (ListedAttention, Vec<Option<u64>>) {
    let stage = stage_with_two_tests(count);
    stage.write_project_config(&format!("[gate]\ntimeout = \"3s\"\ncount = {count:?}\n"));
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "base_gate_red");
    assert!(events_named(&events, "agent_started").is_empty());
    let item = only_attention_item(&mut client).await;
    (item, numbers_of_tests(&events))
}

#[tokio::test]
async fn command_without_a_number_is_shown_before_the_work_starts() {
    for (count, failure, output) in [
        ("echo 7; exit 1", "exited with code 1", "7"),
        (
            "echo seven tests",
            "did not print one whole number",
            "seven tests",
        ),
        ("echo 3; echo 4", "did not print one whole number", "3\n4"),
        (
            "echo 7; sleep 300",
            "was stopped because it ran longer than its time limit",
            "7",
        ),
    ] {
        let (item, numbers) = question_about(count).await;

        assert_eq!(
            item.question,
            format!(
                "The number of tests is unknown: `{count}` {failure}. \
                 Start the work anyway, check again or abandon the task?"
            )
        );
        assert_eq!(item.output, Some(format!("`{count}` {failure}\n{output}")));
        assert_eq!(numbers, [None], "{count}");
    }
}

#[tokio::test]
async fn number_lost_after_the_gate_stops_the_step_with_the_output_of_the_command() {
    let count = "test -f tests/logout.txt || echo broken; ls tests | grep -c logout";
    let stage = stage_with_two_tests(count);
    let (mut client, task) = task_after_its_ready_signal(&stage).await;
    stage.events_with_attention(1, "gate_protection");
    let stop = only_attention_item(&mut client).await;

    soon(client.answer_attention(&task, stop.number, answer("accept")))
        .await
        .unwrap();
    let events = stage.events_with(1, "task_closed");

    let failure = format!("`{count}` exited with code 1");
    assert_eq!(
        stop.question,
        format!(
            "The number of tests is unknown: {failure}. \
             Accept this and pass step `implement`?"
        )
    );
    assert_eq!(stop.output, Some(format!("{failure}\nbroken\n0")));
    assert_eq!(numbers_of_tests(&events), [Some(1), None]);
}

#[tokio::test]
async fn count_interrupted_by_the_restart_ends_its_process_and_starts_over() {
    let mut stage = stage_with_two_tests("true");
    let marker = stage.root().join("count-may-end");
    write_count(
        &stage,
        &format!("test -f {} || sleep 300; echo 2", marker.display()),
    );
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;
    let shell = shell_of_the_running_count(&stage);
    drop(client);

    stage.kill_daemon();
    assert!(process_is_alive(shell));
    fs::write(&marker, "").unwrap();
    stage.start_daemon_again();
    let events = stage.events_with(1, "turn_started");

    wait_until("the shell of the count to end", || !process_is_alive(shell));
    assert_eq!(numbers_of_tests(&events), [Some(2)]);
}

#[tokio::test]
async fn stop_on_a_removed_test_outlives_a_restart() {
    let mut stage = stage_with_two_tests(COUNT_WITH_NOISE);
    let (client, task) = task_after_its_ready_signal(&stage).await;
    stage.events_with_attention(1, "gate_protection");
    drop(client);

    stage.kill_daemon();
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    let stop = only_attention_item(&mut client).await;
    soon(client.answer_attention(&task, stop.number, answer("accept")))
        .await
        .unwrap();
    let events = stage.events_with(1, "task_closed");

    assert_eq!(stop.question, QUESTION_OF_THE_STOP);
    assert_eq!(numbers_of_tests(&events), [Some(2), Some(1)]);
}

#[tokio::test]
async fn stopped_count_ends_its_process_and_the_work_starts() {
    let stage = stage_with_two_tests("sleep 300");
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    let shell = shell_of_the_running_count(&stage);

    soon(client.stop_task(&task)).await.unwrap();
    let events = stage.events_with(1, "turn_started");

    wait_until("the shell of the count to end", || !process_is_alive(shell));
    assert_eq!(events_named(&events, "check_cancelled").len(), 1);
    assert!(attentions_raised(&events, "base_gate_red").is_empty());
}
