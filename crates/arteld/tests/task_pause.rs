mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;
use std::thread;
use std::time::Duration;

use artel_proto::{Event, GateState, ShownTask};
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, refusal_of, soon, step_of,
};
use task_stage::{SCRIPTED_AGENT, TaskStage, events_named, names_of, wait_until};

const LONG_ENOUGH_FOR_WORK_TO_START: Duration = Duration::from_secs(1);

const PLAN_IMPLEMENT: &str = r#"
[[step]]
id = "plan"
instruction = "Write the plan."

[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["test -f feature.txt"]
base_gate = false
"#;

fn stage_with(scenario: &str, steps: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.write_workflow("feature", steps);
    stage
}

fn stage_with_a_gate_until_a_file() -> TaskStage {
    let stage = stage_with("step-done-three-times", "");
    let gate = format!(
        "until test -f '{}'; do sleep 0.05; done",
        stage.root().join("gate-may-end").display()
    );
    stage.write_workflow(
        "feature",
        &format!(
            r#"
[[step]]
id = "implement"
instruction = "Make the gate pass."
gate = [{gate:?}]
base_gate = false

[[step]]
id = "review"
instruction = "Review the feature."
"#
        ),
    );
    stage
}

fn let_the_gate_end(stage: &TaskStage) {
    fs::write(stage.root().join("gate-may-end"), "").unwrap();
}

fn events_after_a_while_on_pause(stage: &TaskStage) -> Vec<Event> {
    thread::sleep(LONG_ENOUGH_FOR_WORK_TO_START);
    stage.events_of_the_task()
}

fn names_since(events: &[Event], kind_name: &str) -> Vec<String> {
    let names = names_of(events);
    let since = names
        .iter()
        .rposition(|name| name == kind_name)
        .unwrap_or_else(|| panic!("no event `{kind_name}` in {names:#?}"));
    names[since..].to_vec()
}

fn steps_of_the_turns(events: &[Event]) -> Vec<Option<&str>> {
    events_named(events, "turn_started")
        .into_iter()
        .map(|event| event.occurrence.step.as_deref())
        .collect()
}

fn gate_of_the_first_step(shown: &ShownTask) -> (GateState, Option<u64>) {
    let gate = shown.steps[0].gate.as_ref().unwrap();
    (gate.state, gate.attempt)
}

#[tokio::test]
async fn turn_running_at_the_pause_ends_with_its_result_and_the_next_one_waits_past_a_restart() {
    let mut stage = stage_with("turn-until-a-file", PLAN_IMPLEMENT);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with(1, "tool_call");

    let paused = soon(client.pause_task(&task)).await.unwrap();
    fs::write(stage.copy_directory().join("turn-may-end"), "").unwrap();
    stage.events_with(2, "step_entered");
    let events_on_pause = events_after_a_while_on_pause(&stage);
    stage.stop_daemon();
    stage.start_daemon_again();
    let events_after_the_restart = events_after_a_while_on_pause(&stage);
    let mut client = client_after_a_restart(&stage).await;
    let shown = soon(client.show_task(&task)).await.unwrap();
    let listed = soon(client.list_tasks(None)).await.unwrap();
    let resumed = soon(client.resume_task(&task)).await.unwrap();
    let events = stage.events_with(1, "task_closed");

    assert_eq!((step_of(&paused), paused.paused), (Some("plan"), true));
    let names_on_pause = names_of(&events_on_pause);
    assert!(
        names_on_pause.ends_with(&["turn_ended", "step_passed", "step_entered"].map(str::to_owned)),
        "{names_on_pause:#?}"
    );
    assert_eq!(names_of(&events_after_the_restart), names_on_pause);
    assert!(shown.paused);
    assert_eq!(
        (step_of(&listed[0]), listed[0].paused),
        (Some("implement"), true)
    );
    assert_eq!(
        (step_of(&resumed), resumed.paused),
        (Some("implement"), false)
    );
    assert_eq!(steps_of_the_turns(&events_on_pause), [Some("plan")]);
    assert_eq!(
        steps_of_the_turns(&events),
        [Some("plan"), Some("implement")]
    );
    assert_eq!(events_named(&events, "turn_interrupted").len(), 0);
}

#[tokio::test]
async fn gate_running_at_the_pause_ends_with_its_result_and_the_next_turn_waits() {
    let stage = stage_with_a_gate_until_a_file();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with(1, "gate_started");

    soon(client.pause_task(&task)).await.unwrap();
    let_the_gate_end(&stage);
    stage.events_with(2, "step_entered");
    let events_on_pause = events_after_a_while_on_pause(&stage);
    soon(client.resume_task(&task)).await.unwrap();
    let events = stage.events_with(2, "turn_started");

    assert_eq!(
        names_since(&events_on_pause, "task_paused"),
        [
            "task_paused",
            "gate_command_finished",
            "gate_finished",
            "step_passed",
            "step_entered",
        ]
    );
    assert_eq!(
        steps_of_the_turns(&events),
        [Some("implement"), Some("review")]
    );
}

#[tokio::test]
async fn gate_lost_with_the_daemon_on_pause_runs_again_only_after_the_pause() {
    let mut stage = stage_with_a_gate_until_a_file();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with(1, "gate_started");
    soon(client.pause_task(&task)).await.unwrap();
    let shown_during_the_gate = soon(client.show_task(&task)).await.unwrap();

    stage.kill_daemon();
    stage.start_daemon_again();
    let events_on_pause = events_after_a_while_on_pause(&stage);
    let mut client = client_after_a_restart(&stage).await;
    let shown_after_the_restart = soon(client.show_task(&task)).await.unwrap();
    soon(client.resume_task(&task)).await.unwrap();
    let_the_gate_end(&stage);
    let events = stage.events_with(1, "step_passed");

    assert_eq!(
        names_since(&events_on_pause, "task_paused"),
        ["task_paused"]
    );
    assert_eq!(
        gate_of_the_first_step(&shown_during_the_gate),
        (GateState::Running, Some(1))
    );
    assert_eq!(
        gate_of_the_first_step(&shown_after_the_restart),
        (GateState::NotRun, None)
    );
    let attempts: Vec<Option<u64>> = events_named(&events, "gate_started")
        .into_iter()
        .map(|event| event.occurrence.attempt)
        .collect();
    assert_eq!(attempts, [Some(1), Some(1)]);
}

#[tokio::test]
async fn copy_of_a_task_paused_before_its_preparation_is_prepared_only_after_the_pause() {
    let mut stage = stage_with("three_turns", PLAN_IMPLEMENT);
    let starts_of_setup = stage.root().join("setup-starts");
    let setup_may_end = stage.root().join("setup-may-end");
    let setup = format!(
        "echo started >> '{}'; until test -f '{}'; do sleep 0.05; done",
        starts_of_setup.display(),
        setup_may_end.display()
    );
    stage.write_project_config(&format!("[worktree]\nsetup = [{setup:?}]\n"));
    let count_the_starts_of_setup =
        || fs::read_to_string(&starts_of_setup).map_or(0, |starts| starts.lines().count());
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    wait_until("the start of setup", || count_the_starts_of_setup() == 1);
    soon(client.pause_task(&task)).await.unwrap();

    stage.kill_daemon();
    stage.start_daemon_again();
    let events_on_pause = events_after_a_while_on_pause(&stage);
    let starts_on_pause = count_the_starts_of_setup();
    let mut client = client_after_a_restart(&stage).await;
    soon(client.resume_task(&task)).await.unwrap();
    fs::write(&setup_may_end, "").unwrap();
    let events = stage.events_with(1, "turn_started");

    assert_eq!(
        names_of(&events_on_pause),
        ["task_created", "step_entered", "task_paused"]
    );
    assert_eq!(starts_on_pause, 1);
    assert_eq!(count_the_starts_of_setup(), 2);
    assert_eq!(steps_of_the_turns(&events), [Some("plan")]);
}

#[tokio::test]
async fn turn_whose_restore_point_was_being_saved_at_the_pause_starts_only_after_it() {
    let stage = stage_with("three_turns", PLAN_IMPLEMENT);
    stage.hold_the_first_checkpoint();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.wait_until_the_first_checkpoint_is_held();

    soon(client.pause_task(&task)).await.unwrap();
    stage.let_the_first_checkpoint_pass();
    let events_on_pause = events_after_a_while_on_pause(&stage);
    soon(client.resume_task(&task)).await.unwrap();
    let events = stage.events_with(1, "turn_started");

    assert_eq!(
        names_since(&events_on_pause, "task_paused"),
        ["task_paused"]
    );
    assert_eq!(
        names_since(&events, "task_resumed")[..3],
        ["task_resumed", "checkpoint_saved", "turn_started"]
    );
}

#[tokio::test]
async fn step_skipped_on_pause_is_left_at_once_and_the_next_one_waits_for_the_end_of_the_pause() {
    let stage = stage_with("left-steps", PLAN_IMPLEMENT);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with(1, "tool_call");

    soon(client.pause_task(&task)).await.unwrap();
    let refusal_of_the_second_pause = refusal_of(soon(client.pause_task(&task)).await);
    soon(client.skip_step(&task)).await.unwrap();
    stage.events_with(2, "step_entered");
    let events_on_pause = events_after_a_while_on_pause(&stage);
    soon(client.resume_task(&task)).await.unwrap();
    let refusal_of_the_second_resume = refusal_of(soon(client.resume_task(&task)).await);
    let events = stage.events_with(2, "turn_started");

    assert_eq!(refusal_of_the_second_pause, "task 1 is paused already");
    assert_eq!(refusal_of_the_second_resume, "task 1 is not paused");
    assert_eq!(
        names_since(&events_on_pause, "task_paused"),
        [
            "task_paused",
            "step_leave_requested",
            "turn_stopped",
            "turn_ended",
            "step_skipped",
            "step_entered",
        ]
    );
    assert_eq!(
        steps_of_the_turns(&events),
        [Some("plan"), Some("implement")]
    );
    let prompt = stage.prompt_of_turn(SCRIPTED_AGENT, 2);
    assert!(
        prompt.starts_with("The human skipped step `plan`."),
        "{prompt}"
    );
}
