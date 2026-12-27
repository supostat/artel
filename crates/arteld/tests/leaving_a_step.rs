mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::{Event, EventKind, GateState, ShownTask, StepProgress};
use task_client::{client_with_the_project, created_task, refusal_of, soon, step_of};
use task_stage::{
    SCRIPTED_AGENT, TaskStage, events_named, name_of, names_of, process_is_alive, wait_until,
};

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

const NOTE_ABOUT_THE_SKIPPED_PLAN: &str = "The human skipped step `plan`. Its work may be \
                                           unfinished, and nothing checked it.\n\nTask: Add the \
                                           cursor\n\nImplement the feature.";

const GIT_THAT_HOLDS_THE_FIRST_CHECKPOINT: &str = r#"stage=$(dirname "$(dirname "$0")")
PATH=${PATH#*:}
export PATH
case "$*" in
  "update-ref refs/checkpoints/1/1 "* | *" update-ref refs/checkpoints/1/1 "*)
    touch "$stage/checkpoint-is-held"
    until test -f "$stage/checkpoint-may-pass"; do sleep 0.05; done
    ;;
esac
exec git "$@"
"#;

fn stage_with(scenario: &str, steps: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.write_workflow("feature", steps);
    stage
}

fn wait_for_a_tool_call_of_turn(stage: &TaskStage, turn: u64) -> Vec<Event> {
    stage.events_when(&format!("a tool call of turn {turn}"), |events| {
        events
            .iter()
            .any(|event| name_of(event) == "tool_call" && event.occurrence.turn == Some(turn))
    })
}

fn names_since_the_leave(events: &[Event]) -> Vec<String> {
    let request = events
        .iter()
        .rposition(|event| name_of(event) == "step_leave_requested")
        .expect("the human asked to leave the step");
    names_of(&events[request..])
}

fn steps_of_the_turns(events: &[Event]) -> Vec<(Option<u64>, Option<&str>)> {
    events_named(events, "turn_started")
        .into_iter()
        .map(|event| (event.occurrence.turn, event.occurrence.step.as_deref()))
        .collect()
}

fn progress_of_the_steps(shown: &ShownTask) -> Vec<(&str, StepProgress, Option<GateState>)> {
    shown
        .steps
        .iter()
        .map(|step| {
            (
                step.id.as_str(),
                step.progress,
                step.gate.as_ref().map(|gate| gate.state),
            )
        })
        .collect()
}

#[tokio::test]
async fn step_skipped_in_its_turn_is_left_after_the_turn_and_the_next_one_learns_of_it() {
    let stage = stage_with("left-steps", PLAN_IMPLEMENT_REVIEW);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    wait_for_a_tool_call_of_turn(&stage, 1);

    let skipped = soon(client.skip_step(&task)).await.unwrap();
    let events = stage.events_with(2, "turn_started");
    let shown = soon(client.show_task(&task)).await.unwrap();

    assert_eq!(step_of(&skipped), Some("plan"));
    assert_eq!(
        names_since_the_leave(&events)[..7],
        [
            "step_leave_requested",
            "turn_stopped",
            "turn_ended",
            "step_skipped",
            "step_entered",
            "checkpoint_saved",
            "turn_started",
        ]
    );
    assert_eq!(
        steps_of_the_turns(&events),
        [(Some(1), Some("plan")), (Some(2), Some("implement"))]
    );
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 2),
        NOTE_ABOUT_THE_SKIPPED_PLAN
    );
    assert_eq!(
        progress_of_the_steps(&shown),
        [
            ("plan", StepProgress::Skipped, None),
            ("implement", StepProgress::Current, Some(GateState::NotRun)),
            ("review", StepProgress::Waiting, None),
        ]
    );
}

#[tokio::test]
async fn steps_after_the_one_the_task_returned_to_wait_again_with_their_gates() {
    let stage = stage_with("left-steps", PLAN_IMPLEMENT_REVIEW);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    wait_for_a_tool_call_of_turn(&stage, 1);
    soon(client.skip_step(&task)).await.unwrap();
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with_attention(2, "no_ready_signal");
    let shown_on_the_review = soon(client.show_task(&task)).await.unwrap();

    let returned = soon(client.return_to_step(&task, "plan", Some("Plan it per subscriber")))
        .await
        .unwrap();
    let shown_after_the_return = soon(client.show_task(&task)).await.unwrap();
    stage.events_with_attention(3, "no_ready_signal");

    assert_eq!(
        progress_of_the_steps(&shown_on_the_review),
        [
            ("plan", StepProgress::Skipped, None),
            ("implement", StepProgress::Passed, Some(GateState::Passed)),
            ("review", StepProgress::Current, None),
        ]
    );
    assert_eq!(step_of(&returned), Some("plan"));
    assert_eq!(
        progress_of_the_steps(&shown_after_the_return),
        [
            ("plan", StepProgress::Current, None),
            ("implement", StepProgress::Waiting, Some(GateState::NotRun)),
            ("review", StepProgress::Waiting, None),
        ]
    );
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 4),
        "The human returned the task from step `review` to step `plan`.\n\n\
         Remarks:\n\
         1. Plan it per subscriber\n\n\
         Task: Add the cursor\n\n\
         Write the plan."
    );
}

#[tokio::test]
async fn gate_of_a_skipped_step_loses_all_its_processes_and_its_late_result_moves_nothing() {
    let stage = stage_with("three_turns", "");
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

[[step]]
id = "review"
instruction = "Review the feature."
"#,
            pid_file_of_the_child.display()
        ),
    );
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "gate_started");
    let EventKind::GateStarted { pid: shell, .. } =
        events_named(&events, "gate_started")[0].occurrence.kind
    else {
        panic!("not a start of a gate command");
    };
    wait_until("the gate to start its child", || {
        fs::read_to_string(&pid_file_of_the_child).is_ok_and(|written| written.ends_with('\n'))
    });
    let child: u32 = fs::read_to_string(&pid_file_of_the_child)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(process_is_alive(shell) && process_is_alive(child));

    let skipped = soon(client.skip_step(&task)).await.unwrap();

    assert_eq!(step_of(&skipped), Some("review"));
    wait_until("the processes of the gate to end", || {
        !process_is_alive(shell) && !process_is_alive(child)
    });
    stage.events_with(1, "gate_finished");
    let events = stage.events_with_attention(2, "no_ready_signal");
    assert_eq!(
        names_since_the_leave(&events)[..4],
        [
            "step_leave_requested",
            "gate_cancelled",
            "step_skipped",
            "step_entered",
        ]
    );
    let [result_of_the_cancelled_gate] = events_named(&events, "gate_finished")[..] else {
        panic!("the cancelled gate ended once: {:#?}", names_of(&events));
    };
    assert_eq!(result_of_the_cancelled_gate.occurrence.step, None);
    let shown = soon(client.show_task(&task)).await.unwrap();
    assert_eq!(
        progress_of_the_steps(&shown),
        [
            (
                "implement",
                StepProgress::Skipped,
                Some(GateState::Cancelled)
            ),
            ("review", StepProgress::Current, None),
        ]
    );
}

#[tokio::test]
async fn restart_completes_the_leave_of_a_turn_that_did_not_end_before_it() {
    let mut stage = stage_with("deaf-to-a-cancel", PLAN_IMPLEMENT_REVIEW);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    let events = wait_for_a_tool_call_of_turn(&stage, 1);
    let EventKind::AgentStarted {
        pid: agent_of_the_earlier_daemon,
        ..
    } = events_named(&events, "agent_started")[0].occurrence.kind
    else {
        panic!("not a start of an agent");
    };
    soon(client.skip_step(&task)).await.unwrap();
    let refusal_of_the_second_leave = refusal_of(soon(client.skip_step(&task)).await);
    let refusal_of_the_return = refusal_of(soon(client.return_to_step(&task, "plan", None)).await);
    let events_before_the_restart = stage.events_of_the_task();

    stage.kill_daemon();
    stage.start_daemon_again();
    let events = stage.events_with_attention(1, "no_ready_signal");

    assert_eq!(
        names_since_the_leave(&events_before_the_restart),
        ["step_leave_requested", "turn_stopped"]
    );
    assert_eq!(
        refusal_of_the_second_leave,
        "task 1 is leaving step `plan` already"
    );
    assert_eq!(refusal_of_the_return, refusal_of_the_second_leave);
    assert_eq!(
        names_since_the_leave(&events)[2..5],
        ["turn_interrupted", "step_skipped", "step_entered"]
    );
    assert_eq!(
        steps_of_the_turns(&events),
        [(Some(1), Some("plan")), (Some(2), Some("implement"))]
    );
    let prompt = stage.prompt_of_turn(SCRIPTED_AGENT, 2);
    assert!(prompt.ends_with(NOTE_ABOUT_THE_SKIPPED_PLAN), "{prompt}");
    wait_until("the agent of the earlier daemon to end", || {
        !process_is_alive(agent_of_the_earlier_daemon)
    });
}

#[tokio::test]
async fn turn_prepared_for_the_step_that_is_left_gets_the_words_of_the_next_step() {
    let stage = stage_with("three_turns", PLAN_IMPLEMENT_REVIEW);
    stage
        .stage
        .write_program("git", GIT_THAT_HOLDS_THE_FIRST_CHECKPOINT);
    let checkpoint_is_held = stage.root().join("checkpoint-is-held");
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    wait_until("the hold of the checkpoint", || checkpoint_is_held.exists());

    let skipped = soon(client.skip_step(&task)).await.unwrap();
    fs::write(stage.root().join("checkpoint-may-pass"), "").unwrap();
    let events = stage.events_with_attention(1, "no_ready_signal");

    assert_eq!(step_of(&skipped), Some("implement"));
    assert_eq!(steps_of_the_turns(&events), [(Some(1), Some("implement"))]);
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 1),
        NOTE_ABOUT_THE_SKIPPED_PLAN
    );
}
