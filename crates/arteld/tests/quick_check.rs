mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::{
    CheckKind, Event, EventKind, MessageDelivery, StepProgress, TaskAddress, TaskOutcome,
};
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, refusal_of, soon,
};
use task_stage::{SCRIPTED_AGENT, TaskStage, events_named, names_of, process_is_alive, wait_until};

const STEP_WITH_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Make the check pass."
gate = ["test -f fixed.txt"]
base_gate = false
"#;

const CHECK_SCRIPT: &str = r#"for part in 1 2 3 4 5; do echo "checked part $part"; done
if test -f fixed.txt; then
    echo "all parts hold"
else
    echo "fixed.txt is missing" >&2
    exit 7
fi
"#;

fn stage_with(scenario: &str, project_config: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.commit_into_repository("check.sh", CHECK_SCRIPT);
    stage.write_project_config(project_config);
    stage.write_workflow("feature", STEP_WITH_A_GATE);
    stage
}

fn command_that_hangs_with_its_child(stage: &TaskStage) -> String {
    format!(
        "echo checking; bash -c 'set -m; sleep 300 & echo $! > {}; wait'",
        stage.root().join("check-child.pid").display()
    )
}

fn stage_with_a_hanging_quick_check(scenario: &str) -> TaskStage {
    let stage = stage_with(scenario, "");
    let command = command_that_hangs_with_its_child(&stage);
    stage.write_project_config(&format!("[gate]\nquick = [{command:?}, \"echo never\"]\n"));
    stage
}

fn pid_of_the_hanging_command(events: &[Event]) -> Option<u32> {
    events
        .iter()
        .find_map(|event| match &event.occurrence.kind {
            EventKind::CheckCommandStarted { command, pid, .. }
                if command.contains("check-child.pid") =>
            {
                Some(*pid)
            }
            _ => None,
        })
}

fn shell_and_child_of_the_hanging_check(stage: &TaskStage) -> [u32; 2] {
    let pid_file_of_the_child = stage.root().join("check-child.pid");
    wait_until("the check to start its child", || {
        fs::read_to_string(&pid_file_of_the_child).is_ok_and(|written| written.ends_with('\n'))
    });
    let child = fs::read_to_string(&pid_file_of_the_child)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let events = stage.events_when("the start of the hanging command", |events| {
        pid_of_the_hanging_command(events).is_some()
    });
    let shell = pid_of_the_hanging_command(&events).unwrap();
    [shell, child]
}

fn wait_for_the_end_of(processes: [u32; 2]) {
    wait_until("the processes of the check to end", || {
        !processes.into_iter().any(process_is_alive)
    });
}

fn finished_commands(events: &[Event]) -> Vec<(&str, Option<i32>, bool)> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::CheckCommandFinished {
                command,
                exit_code,
                timed_out,
                ..
            } => Some((command.as_str(), *exit_code, *timed_out)),
            _ => None,
        })
        .collect()
}

fn results_of_checks(events: &[Event]) -> Vec<(Option<u64>, bool)> {
    events
        .iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::CheckFinished { passed, .. } => Some((event.occurrence.turn, passed)),
            _ => None,
        })
        .collect()
}

async fn task_with_the_check_running(
    stage: &TaskStage,
) -> (artel_proto::OperatorClient, TaskAddress, [u32; 2]) {
    let mut client = client_with_the_project(stage).await;
    let task = created_task(&mut client, "feature").await;
    let processes = shell_and_child_of_the_hanging_check(stage);
    assert!(processes.into_iter().all(process_is_alive));
    (client, task, processes)
}

#[tokio::test]
async fn red_quick_check_goes_to_the_agent_with_the_next_turn_and_spends_no_attempt() {
    let stage = stage_with(
        "red-then-green-quick-check",
        "[gate]\noutput_tail = 2\nquick = [\"sh check.sh\", \"echo second\"]\n",
    );
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    let events_of_the_first_turn = stage.events_with_attention(1, "no_ready_signal");
    soon(client.send_message(&task, "Go on", MessageDelivery::AfterTurn))
        .await
        .unwrap();
    stage.events_with_attention(2, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "task_closed");

    let names = names_of(&events_of_the_first_turn);
    let turn_ended = names.iter().position(|name| name == "turn_ended").unwrap();
    assert_eq!(
        names[turn_ended + 1..],
        [
            "check_command_started",
            "check_command_finished",
            "check_command_started",
            "check_command_finished",
            "check_finished",
            "attention_raised",
        ]
    );
    let red_command = &events_of_the_first_turn[turn_ended + 2];
    assert_eq!(
        red_command.occurrence.kind,
        EventKind::CheckCommandFinished {
            check: CheckKind::Quick,
            command: "sh check.sh".to_owned(),
            exit_code: Some(7),
            timed_out: false,
            tests: None,
        }
    );
    assert_eq!(red_command.occurrence.turn, Some(1));
    assert_eq!(red_command.occurrence.step.as_deref(), Some("implement"));
    assert!(red_command.occurrence.duration_milliseconds.is_some());
    assert_eq!(
        stage.body_text(red_command),
        "checked part 1\nchecked part 2\nchecked part 3\nchecked part 4\nchecked part 5\n\
         fixed.txt is missing\n"
    );
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 2),
        "The quick check after the previous turn failed.\n\n\
         `sh check.sh` exited with code 7.\n\n\
         The end of its output:\n\
         checked part 5\n\
         fixed.txt is missing\n\n\
         Fix the cause as you go on with the step.\n\n\
         Go on"
    );
    assert_eq!(
        results_of_checks(&events),
        [(Some(1), false), (Some(2), true)]
    );
    let [gate_finished] = events_named(&events, "gate_finished")[..] else {
        panic!("the gate ran once: {:#?}", names_of(&events));
    };
    assert_eq!(
        gate_finished.occurrence.kind,
        EventKind::GateFinished { passed: true }
    );
    assert_eq!(gate_finished.occurrence.attempt, Some(1));
}

#[tokio::test]
async fn time_limit_covers_the_whole_list_and_ends_the_command_with_its_children() {
    let stage = stage_with("three_turns", "");
    let hanging_command = command_that_hangs_with_its_child(&stage);
    stage.write_project_config(&format!(
        "[gate]\nquick_timeout = \"3s\"\nquick = [\"echo red; exit 3\", \"sleep 1\", {hanging_command:?}, \"echo never\"]\n"
    ));
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "no_ready_signal");
    soon(client.send_message(&task, "Go on", MessageDelivery::AfterTurn))
        .await
        .unwrap();
    stage.events_with(2, "turn_ended");

    assert_eq!(
        finished_commands(&events),
        [
            ("echo red; exit 3", Some(3), false),
            ("sleep 1", Some(0), false),
            (hanging_command.as_str(), None, true),
        ]
    );
    assert_eq!(results_of_checks(&events), [(Some(1), false)]);
    wait_for_the_end_of(shell_and_child_of_the_hanging_check(&stage));
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 2),
        "The quick check after the previous turn failed.\n\n\
         `echo red; exit 3` exited with code 3.\n\n\
         The end of its output:\n\
         red\n\n\
         Fix the cause as you go on with the step.\n\n\
         Go on"
    );
}

#[tokio::test]
async fn commands_share_one_time_limit() {
    let stage = stage_with(
        "three_turns",
        "[gate]\nquick_timeout = \"3s\"\nquick = [\"sleep 2\", \"sleep 2; true\", \"echo never\"]\n",
    );
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with(1, "check_finished");

    assert_eq!(
        finished_commands(&events),
        [("sleep 2", Some(0), false), ("sleep 2; true", None, true)]
    );
}

#[tokio::test]
async fn stop_ends_the_processes_of_the_quick_check_and_its_late_result_moves_nothing() {
    let stage = stage_with_a_hanging_quick_check("three_turns");
    let (mut client, task, processes) = task_with_the_check_running(&stage).await;

    let stopped = soon(client.stop_task(&task)).await.unwrap();

    assert_eq!(stopped.step.as_deref(), Some("implement"));
    wait_for_the_end_of(processes);
    let events = stage.events_with(1, "check_command_finished");
    let names = names_of(&events);
    let cancelled = names
        .iter()
        .position(|name| name == "check_cancelled")
        .unwrap();
    assert_eq!(events[cancelled].occurrence.turn, Some(1));
    assert_eq!(
        events[cancelled].occurrence.step.as_deref(),
        Some("implement")
    );
    assert_eq!(names[cancelled + 1..], ["check_command_finished"]);
    let late_result = &events[cancelled + 1].occurrence;
    assert_eq!(
        (late_result.turn, late_result.step.as_deref()),
        (Some(1), None)
    );
    assert_eq!(
        refusal_of(soon(client.stop_task(&task)).await),
        "task 1 runs neither a turn nor a gate now"
    );
    let shown = soon(client.show_task(&task)).await.unwrap();
    assert_eq!(shown.steps[0].progress, StepProgress::Current);
    assert_eq!(shown.stalled, None);
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 1);
}

#[tokio::test]
async fn message_for_now_ends_the_quick_check_and_reaches_the_agent() {
    let stage = stage_with_a_hanging_quick_check("three_turns");
    let (mut client, task, processes) = task_with_the_check_running(&stage).await;

    soon(client.send_message(&task, "The plan changed", MessageDelivery::Now))
        .await
        .unwrap();
    let events = stage.events_with(2, "turn_ended");

    wait_for_the_end_of(processes);
    assert_eq!(events_named(&events, "check_cancelled").len(), 1);
    assert_eq!(stage.prompt_of_turn(SCRIPTED_AGENT, 2), "The plan changed");
    soon(client.stop_task(&task)).await.unwrap();
}

#[tokio::test]
async fn abandoned_task_ends_the_processes_of_the_quick_check() {
    let stage = stage_with_a_hanging_quick_check("three_turns");
    let (mut client, task, processes) = task_with_the_check_running(&stage).await;

    let abandoned = soon(client.abandon_task(&task)).await.unwrap();

    assert_eq!(abandoned.outcome, Some(TaskOutcome::Abandoned));
    wait_for_the_end_of(processes);
}

#[tokio::test]
async fn quick_check_interrupted_by_the_restart_starts_over_after_the_same_turn() {
    let mut stage = stage_with("three_turns", "");
    let leave_to_pass = stage.root().join("check-may-pass");
    let hanging_command = command_that_hangs_with_its_child(&stage);
    stage.write_project_config(&format!(
        "[gate]\nquick = [\"echo red; exit 3\", {:?}]\n",
        format!(
            "test -f {} || {{ {hanging_command}; }}",
            leave_to_pass.display()
        )
    ));
    let (client, task, processes) = task_with_the_check_running(&stage).await;
    stage.events_with(1, "check_command_finished");
    drop(client);

    stage.kill_daemon();
    assert!(processes.into_iter().all(process_is_alive));
    fs::write(&leave_to_pass, "").unwrap();
    stage.start_daemon_again();
    let events = stage.events_with_attention(1, "no_ready_signal");
    let mut client = client_after_a_restart(&stage).await;
    soon(client.send_message(&task, "Go on", MessageDelivery::AfterTurn))
        .await
        .unwrap();
    stage.events_with(2, "turn_ended");

    wait_for_the_end_of(processes);
    assert_eq!(events_named(&events, "turn_started").len(), 1);
    assert_eq!(events_named(&events, "check_command_started").len(), 4);
    assert_eq!(results_of_checks(&events), [(Some(1), false)]);
    let prompt = stage.prompt_of_turn(SCRIPTED_AGENT, 2);
    assert_eq!(
        prompt
            .matches("`echo red; exit 3` exited with code 3.")
            .count(),
        1,
        "{prompt}"
    );
}
