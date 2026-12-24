mod daemon_stage;
mod task_client;
mod task_stage;

use artel_proto::{ChosenAnswer, EventKind, MessageDelivery, StepMode};
use task_client::{client_with_the_project, created_task, only_attention_item, soon};
use task_stage::{SCRIPTED_AGENT, TaskStage, attentions_raised, events_named, names_of};

const AUTO_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const DIALOG_STEP: &str = r#"
[[step]]
id = "discuss"
mode = "dialog"
instruction = "Discuss the plan."
"#;

const QUESTION_OF_THE_HUMAN: &str = "What about the tests?";

fn stage_with(scenario: &str, steps: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.write_workflow("feature", steps);
    stage
}

fn modes_switched_to(events: &[artel_proto::Event]) -> Vec<&EventKind> {
    events_named(events, "mode_switched")
        .into_iter()
        .map(|event| &event.occurrence.kind)
        .collect()
}

#[tokio::test]
async fn mode_switched_between_the_turns_of_a_step_keeps_the_session_and_stops_the_nudges() {
    let stage = stage_with("three_turns", AUTO_STEP);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");

    soon(client.set_mode(&task, StepMode::Dialog))
        .await
        .unwrap();
    let attention_in_the_dialog = soon(client.list_attention()).await.unwrap();
    let shown_in_the_dialog = soon(client.show_task(&task)).await.unwrap();
    soon(client.send_message(&task, QUESTION_OF_THE_HUMAN, MessageDelivery::AfterTurn))
        .await
        .unwrap();
    stage.events_with(2, "turn_ended");
    soon(client.set_mode(&task, StepMode::Auto)).await.unwrap();
    let events = stage.events_with_attention(2, "no_ready_signal");

    assert_eq!(attention_in_the_dialog, []);
    assert_eq!(shown_in_the_dialog.steps[0].mode, StepMode::Dialog);
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 2),
        QUESTION_OF_THE_HUMAN
    );
    assert_eq!(
        modes_switched_to(&events),
        [
            &EventKind::ModeSwitched {
                mode: StepMode::Dialog
            },
            &EventKind::ModeSwitched {
                mode: StepMode::Auto
            },
        ]
    );
    let names = names_of(&events);
    let end_of_the_turn_in_the_dialog =
        names.iter().rposition(|name| name == "turn_ended").unwrap();
    assert_eq!(
        names[end_of_the_turn_in_the_dialog + 1..],
        ["mode_switched", "attention_raised"]
    );
    assert_eq!(events_named(&events, "turn_started").len(), 2);
    assert_eq!(events_named(&events, "session_opened").len(), 1);
    assert_eq!(events_named(&events, "agent_started").len(), 1);
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 2);
}

#[tokio::test]
async fn mode_switched_in_the_middle_of_a_turn_lets_the_turn_end_without_a_nudge() {
    let stage = stage_with("permission-outside", AUTO_STEP);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "permission");

    soon(client.set_mode(&task, StepMode::Dialog))
        .await
        .unwrap();
    let request = only_attention_item(&mut client).await;
    soon(client.answer_attention(
        &task,
        request.number,
        ChosenAnswer::Option("allow".to_owned()),
    ))
    .await
    .unwrap();
    let events = stage.events_with(1, "turn_ended");
    let attention_after_the_turn = soon(client.list_attention()).await.unwrap();

    assert_eq!(attention_after_the_turn, []);
    assert_eq!(
        attentions_raised(&events, "no_ready_signal"),
        Vec::<&_>::new()
    );
    let names = names_of(&events);
    let turn_started = names
        .iter()
        .position(|name| name == "turn_started")
        .unwrap();
    let mode_switched = names
        .iter()
        .position(|name| name == "mode_switched")
        .unwrap();
    assert!(turn_started < mode_switched);
    assert_eq!(names.last().map(String::as_str), Some("turn_ended"));
    assert_eq!(events_named(&events, "session_opened").len(), 1);
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 1);
}

#[tokio::test]
async fn dialog_step_waits_for_the_human_and_the_first_turn_carries_the_instruction_with_the_message()
 {
    let stage = stage_with("three_turns", DIALOG_STEP);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with(1, "copy_script_finished");
    let attention_before_the_message = soon(client.list_attention()).await.unwrap();

    let queued =
        soon(client.send_message(&task, QUESTION_OF_THE_HUMAN, MessageDelivery::AfterTurn))
            .await
            .unwrap();
    stage.events_with(1, "turn_ended");
    soon(client.set_mode(&task, StepMode::Auto)).await.unwrap();
    let events = stage.events_with_attention(1, "no_ready_signal");

    assert_eq!(attention_before_the_message, []);
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 1),
        format!("Task: Add the cursor\n\nDiscuss the plan.\n\n{QUESTION_OF_THE_HUMAN}")
    );
    let names = names_of(&events);
    let message_queued = events
        .iter()
        .position(|event| event.sequence_number == queued.number)
        .unwrap();
    assert!(
        !names[..message_queued].contains(&"turn_started".to_owned()),
        "a turn started before the human spoke: {names:#?}"
    );
    let end_of_the_only_turn = names.iter().position(|name| name == "turn_ended").unwrap();
    assert_eq!(
        names[end_of_the_only_turn + 1..],
        ["mode_switched", "attention_raised"]
    );
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 1);
}
