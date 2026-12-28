mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::{EventKind, GateState, OperatorClient, StepProgress, TaskAddress, TaskOutcome};
use task_client::{client_with_the_project, created_task, refusal_of, soon};
use task_stage::{SCRIPTED_AGENT, TaskStage, events_named, names_of, process_is_alive, wait_until};

const STEP_WITH_A_CHECK: &str = r#"
[[step]]
id = "implement"
instruction = "Make the check pass."
gate = ["sh check.sh"]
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

const OUTPUT_OF_THE_RED_CHECK: &str = "checked part 1\nchecked part 2\nchecked part 3\n\
                                       checked part 4\nchecked part 5\nfixed.txt is missing\n";

const OUTPUT_OF_THE_GREEN_CHECK: &str = "checked part 1\nchecked part 2\nchecked part 3\n\
                                         checked part 4\nchecked part 5\nall parts hold\n";

fn stage_with(scenario: &str) -> TaskStage {
    TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario)
}

async fn task_with_a_gate_that_hangs_with_its_child(
    stage: &TaskStage,
) -> (OperatorClient, TaskAddress, [u32; 2]) {
    let pid_file_of_the_child = stage.root().join("gate-child.pid");
    stage.write_workflow(
        "feature",
        &format!(
            r#"
[[step]]
id = "implement"
instruction = "Make the gate pass."
gate = ["bash -c 'set -m; sleep 300 & echo $! > {}; wait'"]
base_gate = false
"#,
            pid_file_of_the_child.display()
        ),
    );
    let mut client = client_with_the_project(stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "gate_started");
    let [gate_started] = events_named(&events, "gate_started")[..] else {
        panic!("the gate started once: {:#?}", names_of(&events));
    };
    let EventKind::GateStarted { pid: shell, .. } = gate_started.occurrence.kind else {
        panic!("not a start of a gate command");
    };
    wait_until("the gate to start its child", || {
        fs::read_to_string(&pid_file_of_the_child).is_ok_and(|written| written.ends_with('\n'))
    });
    let child = fs::read_to_string(&pid_file_of_the_child)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let processes = [shell, child];
    assert!(processes.into_iter().all(process_is_alive));
    (client, task, processes)
}

fn wait_for_the_end_of(processes: [u32; 2]) {
    wait_until("the processes of the gate to end", || {
        !processes.into_iter().any(process_is_alive)
    });
}

#[tokio::test]
async fn red_gate_gives_the_agent_the_end_of_its_output_and_the_second_attempt_passes() {
    let stage = stage_with("red-then-green-gate");
    stage.commit_into_repository("check.sh", CHECK_SCRIPT);
    stage.write_project_config("[gate]\noutput_tail = 2\n");
    stage.write_workflow("feature", STEP_WITH_A_CHECK);
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with_attention(2, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "task_closed");

    let finished_gates: Vec<(Option<u64>, &EventKind)> = events_named(&events, "gate_finished")
        .into_iter()
        .map(|event| (event.occurrence.attempt, &event.occurrence.kind))
        .collect();
    assert_eq!(
        finished_gates,
        [
            (Some(1), &EventKind::GateFinished { passed: false }),
            (Some(2), &EventKind::GateFinished { passed: true }),
        ]
    );
    let [red_command, green_command] = events_named(&events, "gate_command_finished")[..] else {
        panic!("the check ran twice: {:#?}", names_of(&events));
    };
    assert_eq!(
        red_command.occurrence.kind,
        EventKind::GateCommandFinished {
            command: "sh check.sh".to_owned(),
            exit_code: Some(7),
            timed_out: false,
        }
    );
    assert_eq!(red_command.occurrence.attempt, Some(1));
    assert!(red_command.occurrence.duration_milliseconds.is_some());
    assert_eq!(stage.body_text(red_command), OUTPUT_OF_THE_RED_CHECK);
    assert_eq!(
        green_command.occurrence.kind,
        EventKind::GateCommandFinished {
            command: "sh check.sh".to_owned(),
            exit_code: Some(0),
            timed_out: false,
        }
    );
    assert_eq!(stage.body_text(green_command), OUTPUT_OF_THE_GREEN_CHECK);
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 2),
        "Gate attempt 1 failed: `sh check.sh` exited with code 7.\n\n\
         The end of its output:\n\
         checked part 5\n\
         fixed.txt is missing\n\n\
         Fix the cause and signal again that the step is ready."
    );
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 2);
}

#[tokio::test]
async fn every_command_of_a_gate_writes_the_pid_and_the_start_of_its_process() {
    let stage = stage_with("red-then-green-gate");
    stage.commit_into_repository("check.sh", CHECK_SCRIPT);
    stage.write_workflow("feature", STEP_WITH_A_CHECK);
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "gate_finished");

    let [gate_started] = events_named(&events, "gate_started")[..] else {
        panic!("the gate has one command: {:#?}", names_of(&events));
    };
    let EventKind::GateStarted {
        command,
        pid,
        started_at,
    } = &gate_started.occurrence.kind
    else {
        panic!("not a start of a gate command");
    };
    assert_eq!(command, "sh check.sh");
    assert!(*pid > 0);
    assert!(started_at.is_some());
    assert_eq!(gate_started.occurrence.attempt, Some(1));
    assert_eq!(gate_started.occurrence.step.as_deref(), Some("implement"));
    let shown = soon(client.show_task(&task)).await.unwrap();
    let gate = shown.steps[0].gate.as_ref().unwrap();
    assert_eq!((gate.state, gate.attempt), (GateState::Failed, Some(1)));
}

#[tokio::test]
async fn gate_stops_at_its_first_failed_command() {
    let stage = stage_with("three_turns");
    stage.write_workflow(
        "feature",
        r#"
[[step]]
id = "implement"
instruction = "Make the gate pass."
gate = ["echo first", "echo second; exit 3", "echo third"]
base_gate = false
"#,
    );
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "gate_finished");

    let commands_and_outputs: Vec<(EventKind, String)> =
        events_named(&events, "gate_command_finished")
            .into_iter()
            .map(|event| (event.occurrence.kind.clone(), stage.body_text(event)))
            .collect();
    assert_eq!(
        commands_and_outputs,
        [
            (
                EventKind::GateCommandFinished {
                    command: "echo first".to_owned(),
                    exit_code: Some(0),
                    timed_out: false,
                },
                "first\n".to_owned()
            ),
            (
                EventKind::GateCommandFinished {
                    command: "echo second; exit 3".to_owned(),
                    exit_code: Some(3),
                    timed_out: false,
                },
                "second\n".to_owned()
            ),
        ]
    );
}

#[tokio::test]
async fn stopped_gate_loses_all_its_processes_and_the_step_stays_current() {
    let stage = stage_with("three_turns");
    let (mut client, task, processes) = task_with_a_gate_that_hangs_with_its_child(&stage).await;

    let stopped = soon(client.stop_task(&task)).await.unwrap();

    assert_eq!(stopped.step.as_deref(), Some("implement"));
    wait_for_the_end_of(processes);
    stage.events_with(1, "gate_cancelled");
    let events = stage.events_with(1, "gate_finished");
    let [result_of_the_stopped_gate] = events_named(&events, "gate_finished")[..] else {
        panic!("the stopped gate ended once: {:#?}", names_of(&events));
    };
    assert_eq!(result_of_the_stopped_gate.occurrence.step, None);
    let shown = soon(client.show_task(&task)).await.unwrap();
    assert_eq!(shown.outcome, None);
    assert_eq!(shown.steps[0].progress, StepProgress::Current);
    let gate = shown.steps[0].gate.as_ref().unwrap();
    assert_eq!((gate.state, gate.attempt), (GateState::Cancelled, Some(1)));
    assert_eq!(
        refusal_of(soon(client.stop_task(&task)).await),
        "task 1 runs neither a turn nor a gate now"
    );
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 1);
}

#[tokio::test]
async fn gate_of_an_abandoned_task_loses_all_its_processes_and_is_not_shown_as_running() {
    let stage = stage_with("three_turns");
    let (mut client, task, processes) = task_with_a_gate_that_hangs_with_its_child(&stage).await;

    let abandoned = soon(client.abandon_task(&task)).await.unwrap();

    assert_eq!(abandoned.outcome, Some(TaskOutcome::Abandoned));
    wait_for_the_end_of(processes);
    stage.events_with(1, "copy_script_finished");
    let shown = soon(client.show_task(&task)).await.unwrap();
    let gate = shown.steps[0].gate.as_ref().unwrap();
    assert_eq!((gate.state, gate.attempt), (GateState::NotRun, None));
}
