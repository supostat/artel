mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::{AttentionReason, ChosenAnswer, CopyScript, Event, EventKind, TaskOutcome};
use daemon_stage::Place;
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, only_attention_item, soon,
};
use task_stage::{SCRIPTED_AGENT, TaskStage, events_named, process_is_alive, wait_until};

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const TIMED_OUT_SETUP: EventKind = EventKind::CopyScriptFinished {
    script: CopyScript::Setup,
    exit_code: None,
    timed_out: true,
};

fn stage() -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "single_turn");
    stage.write_workflow("feature", ONE_STEP);
    stage
}

fn command_that_hangs_with_its_child(stage: &TaskStage) -> String {
    format!(
        "bash -c 'set -m; sleep 300 & echo $$ $! > {}; wait'",
        stage.root().join("script.pids").display()
    )
}

fn wait_for_the_end_of_the_script(stage: &TaskStage) {
    let written = fs::read_to_string(stage.root().join("script.pids")).unwrap();
    let processes: Vec<u32> = written
        .split_whitespace()
        .map(|pid| pid.parse().unwrap())
        .collect();
    assert_eq!(processes.len(), 2);
    wait_until("the processes of the script to end", || {
        processes.iter().all(|pid| !process_is_alive(*pid))
    });
}

fn scripts_of(events: &[Event]) -> Vec<&EventKind> {
    events_named(events, "copy_script_finished")
        .into_iter()
        .map(|event| &event.occurrence.kind)
        .collect()
}

#[tokio::test]
async fn setup_over_its_limit_is_shown_to_the_human_and_retry_prepares_the_copy_again() {
    let _place = Place::on_its_own();
    let stage = stage();
    let hanging_command = command_that_hangs_with_its_child(&stage);
    stage.write_project_config(&format!(
        "[worktree]\ntimeout = \"2s\"\nsetup = [\"echo installing\", {hanging_command:?}, \"echo never run\"]\n"
    ));
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "copy_setup_failed");
    let failure = only_attention_item(&mut client).await;

    assert_eq!(scripts_of(&events), [&TIMED_OUT_SETUP]);
    wait_for_the_end_of_the_script(&stage);
    assert_eq!(failure.reason, AttentionReason::CopySetupFailed);
    assert_eq!(
        failure.question,
        "`setup` of the working copy was stopped because it ran longer than its time limit. \
         Run it again or abandon the task?"
    );
    let answers: Vec<&str> = failure
        .options
        .iter()
        .map(|option| option.id.as_str())
        .collect();
    assert_eq!(answers, ["retry", "abandon"]);
    assert_eq!(
        failure.output,
        Some(format!(
            "$ echo installing\ninstalling\n$ {hanging_command}\n"
        ))
    );
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 0);

    stage.write_project_config("[worktree]\nsetup = [\"echo installed > installed.txt\"]\n");
    soon(client.answer_attention(
        &task,
        failure.number,
        ChosenAnswer::Option("retry".to_owned()),
    ))
    .await
    .unwrap();
    let events = stage.events_with(1, "turn_ended");

    assert_eq!(
        scripts_of(&events),
        [
            &TIMED_OUT_SETUP,
            &EventKind::CopyScriptFinished {
                script: CopyScript::Setup,
                exit_code: Some(0),
                timed_out: false,
            },
        ]
    );
    assert_eq!(
        fs::read_to_string(stage.copy_directory().join("installed.txt")).unwrap(),
        "installed\n"
    );
}

#[tokio::test]
async fn limit_counts_for_the_whole_script() {
    let stage = stage();
    stage.write_project_config(
        "[worktree]\ntimeout = \"3s\"\nsetup = [\"sleep 2\", \"sleep 2\", \"echo never run\"]\n",
    );
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "copy_setup_failed");

    assert_eq!(scripts_of(&events), [&TIMED_OUT_SETUP]);
}

#[tokio::test]
async fn teardown_over_its_limit_is_ended_and_its_copy_counts_as_folded() {
    let mut stage = stage();
    let hanging_command = command_that_hangs_with_its_child(&stage);
    stage.write_project_config(&format!(
        "[worktree]\ntimeout = \"2s\"\nteardown = [{hanging_command:?}]\n"
    ));
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with(1, "turn_ended");

    let abandoned = soon(client.abandon_task(&task)).await.unwrap();
    let events = stage.events_with(2, "copy_script_finished");

    assert_eq!(abandoned.outcome, Some(TaskOutcome::Abandoned));
    assert_eq!(
        scripts_of(&events)[1],
        &EventKind::CopyScriptFinished {
            script: CopyScript::Teardown,
            exit_code: None,
            timed_out: true,
        }
    );
    wait_for_the_end_of_the_script(&stage);
    assert_eq!(soon(client.list_attention()).await.unwrap(), []);

    stage.stop_daemon();
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    let removed = soon(client.remove_copy(&task, false)).await.unwrap();

    assert_eq!(removed.outcome, Some(TaskOutcome::Abandoned));
    assert_eq!(scripts_of(&stage.events_of_the_task()).len(), 2);
}
