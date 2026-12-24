mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;
use std::path::{Path, PathBuf};

use artel_proto::{
    ChosenAnswer, Event, EventKind, MessageDelivery, OperatorClient, TaskAddress, TaskOutcome,
};
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, only_attention_item, soon,
};
use task_stage::{
    SCRIPTED_AGENT, TaskStage, attentions_raised, events_named, names_of, process_is_alive,
    wait_until,
};

fn stage() -> TaskStage {
    TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "three_turns")
}

fn write_step_with_the_gate(stage: &TaskStage, commands: &[&str]) {
    stage.write_workflow(
        "feature",
        &format!(
            "[[step]]\nid = \"implement\"\ninstruction = \"Make the check pass.\"\ngate = {commands:?}\n"
        ),
    );
}

fn command_that_passes_with(marker: &Path) -> String {
    format!(
        "echo first; echo second; echo third; test -f {}",
        marker.display()
    )
}

fn command_that_hangs_with_its_child(stage: &TaskStage) -> String {
    format!(
        "test -f {} || bash -c 'set -m; sleep 300 & echo $! > {}; wait'",
        marker_of(stage).display(),
        pid_file_of_the_child(stage).display()
    )
}

fn marker_of(stage: &TaskStage) -> PathBuf {
    stage.root().join("gate-may-pass")
}

fn pid_file_of_the_child(stage: &TaskStage) -> PathBuf {
    stage.root().join("gate-child.pid")
}

fn stage_with_a_hanging_gate() -> TaskStage {
    let stage = stage();
    let command_that_is_red_first = format!("echo red; test -f {}", marker_of(&stage).display());
    let hanging_command = command_that_hangs_with_its_child(&stage);
    write_step_with_the_gate(&stage, &[&command_that_is_red_first, &hanging_command]);
    stage
}

fn shell_and_child_of_the_hanging_command(stage: &TaskStage) -> [u32; 2] {
    let pid_file = pid_file_of_the_child(stage);
    wait_until("the gate to start its child", || {
        fs::read_to_string(&pid_file).is_ok_and(|written| written.ends_with('\n'))
    });
    let child = fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let events = stage.events_with(2, "check_command_started");
    let EventKind::CheckCommandStarted { pid: shell, .. } =
        events_named(&events, "check_command_started")[1]
            .occurrence
            .kind
    else {
        panic!("not a start of a command");
    };
    [shell, child]
}

fn wait_for_the_end_of(processes: [u32; 2]) {
    wait_until("the processes of the base gate to end", || {
        !processes.into_iter().any(process_is_alive)
    });
}

async fn task_with_the_base_gate_running(
    stage: &TaskStage,
) -> (OperatorClient, TaskAddress, [u32; 2]) {
    let mut client = client_with_the_project(stage).await;
    let task = created_task(&mut client, "feature").await;
    let processes = shell_and_child_of_the_hanging_command(stage);
    assert!(processes.into_iter().all(process_is_alive));
    (client, task, processes)
}

fn answer(option: &str) -> ChosenAnswer {
    ChosenAnswer::Option(option.to_owned())
}

fn finished_commands(events: &[Event]) -> Vec<(Option<i32>, bool)> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::CheckCommandFinished {
                exit_code,
                timed_out,
                ..
            } => Some((*exit_code, *timed_out)),
            _ => None,
        })
        .collect()
}

fn results_of_the_base_gate(events: &[Event]) -> Vec<bool> {
    events
        .iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::CheckFinished { passed, .. } => Some(passed),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn red_gate_is_shown_before_an_agent_starts_and_a_green_retry_starts_the_work() {
    let stage = stage();
    let marker = marker_of(&stage);
    let command = command_that_passes_with(&marker);
    stage.write_project_config("[gate]\noutput_tail = 2\n");
    write_step_with_the_gate(&stage, &[&command, "echo whole"]);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    let events_until_the_question = stage.events_with_attention(1, "base_gate_red");
    let item = only_attention_item(&mut client).await;

    fs::write(&marker, "").unwrap();
    soon(client.answer_attention(&task, item.number, answer("retry")))
        .await
        .unwrap();
    let events = stage.events_with(1, "turn_ended");

    let names = names_of(&events_until_the_question);
    let copy_created = names
        .iter()
        .position(|name| name == "copy_created")
        .unwrap();
    let first_command = names
        .iter()
        .position(|name| name == "check_command_started")
        .unwrap();
    assert!(copy_created < first_command, "{names:#?}");
    assert_eq!(
        names[first_command..],
        [
            "check_command_started",
            "check_command_finished",
            "check_command_started",
            "check_command_finished",
            "check_finished",
            "attention_raised",
        ]
    );
    assert!(events_named(&events_until_the_question, "agent_started").is_empty());
    let failure = format!("`{command}` exited with code 1");
    assert_eq!(
        item.question,
        format!(
            "The gate is red before the work starts: {failure}. \
             Start the work anyway, run the gate again or abandon the task?"
        )
    );
    let options: Vec<&str> = item
        .options
        .iter()
        .map(|option| option.id.as_str())
        .collect();
    assert_eq!(options, ["continue", "retry", "abandon"]);
    assert_eq!(item.output, Some(format!("{failure}\nsecond\nthird")));
    assert_eq!(results_of_the_base_gate(&events), [false, true]);
    assert_eq!(events_named(&events, "turn_started").len(), 1);
}

#[tokio::test]
async fn every_command_runs_with_its_own_time_limit_and_continue_starts_the_work() {
    let stage = stage();
    write_step_with_the_gate(&stage, &["sleep 2", "sleep 300", "exit 5", "sleep 2; true"]);
    stage.write_project_config("[gate]\ntimeout = \"4s\"\n");
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "base_gate_red");
    let item = only_attention_item(&mut client).await;
    soon(client.answer_attention(&task, item.number, answer("continue")))
        .await
        .unwrap();
    stage.events_with(1, "turn_ended");

    assert_eq!(
        finished_commands(&events),
        [
            (Some(0), false),
            (None, true),
            (Some(5), false),
            (Some(0), false)
        ]
    );
    assert_eq!(results_of_the_base_gate(&events), [false]);
}

#[tokio::test]
async fn base_gate_interrupted_by_the_restart_ends_its_processes_and_starts_over() {
    let mut stage = stage_with_a_hanging_gate();
    let (client, _, processes) = task_with_the_base_gate_running(&stage).await;
    stage.events_with(1, "check_command_finished");
    drop(client);

    stage.kill_daemon();
    assert!(processes.into_iter().all(process_is_alive));
    fs::write(marker_of(&stage), "").unwrap();
    stage.start_daemon_again();
    let events = stage.events_with(1, "turn_ended");

    wait_for_the_end_of(processes);
    assert_eq!(events_named(&events, "check_command_started").len(), 4);
    assert_eq!(
        finished_commands(&events),
        [(Some(1), false), (Some(0), false), (Some(0), false)]
    );
    assert_eq!(results_of_the_base_gate(&events), [true]);
}

#[tokio::test]
async fn red_gate_waits_for_the_answer_over_a_restart() {
    let mut stage = stage();
    write_step_with_the_gate(&stage, &["exit 5"]);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "base_gate_red");
    let item_before_the_restart = only_attention_item(&mut client).await;
    drop(client);

    stage.kill_daemon();
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    let item = only_attention_item(&mut client).await;
    let events_before_the_answer = stage.events();
    soon(client.answer_attention(&task, item.number, answer("continue")))
        .await
        .unwrap();
    let events = stage.events_with(1, "turn_ended");

    assert_eq!(item, item_before_the_restart);
    assert!(events_named(&events_before_the_answer, "agent_started").is_empty());
    assert_eq!(events_named(&events, "check_command_started").len(), 1);
}

#[tokio::test]
async fn stop_ends_the_processes_and_the_waiting_message_goes_with_the_first_turn() {
    let stage = stage_with_a_hanging_gate();
    let (mut client, task, processes) = task_with_the_base_gate_running(&stage).await;
    soon(client.send_message(&task, "Start with the tests", MessageDelivery::Now))
        .await
        .unwrap();
    assert!(processes.into_iter().all(process_is_alive));

    soon(client.stop_task(&task)).await.unwrap();
    let events = stage.events_with(1, "turn_ended");

    wait_for_the_end_of(processes);
    assert_eq!(events_named(&events, "check_cancelled").len(), 1);
    assert!(events_named(&events, "check_finished").is_empty());
    assert!(attentions_raised(&events, "base_gate_red").is_empty());
    let prompt = stage.prompt_of_turn(SCRIPTED_AGENT, 1);
    assert!(prompt.contains("Make the check pass."), "{prompt}");
    assert!(prompt.contains("Start with the tests"), "{prompt}");
}

#[tokio::test]
async fn abandoned_task_ends_the_processes_of_the_base_gate() {
    let stage = stage_with_a_hanging_gate();
    let (mut client, task, processes) = task_with_the_base_gate_running(&stage).await;

    let abandoned = soon(client.abandon_task(&task)).await.unwrap();

    assert_eq!(abandoned.outcome, Some(TaskOutcome::Abandoned));
    wait_for_the_end_of(processes);
    let events = stage.events_with(1, "copy_script_finished");
    assert!(events_named(&events, "agent_started").is_empty());
}
