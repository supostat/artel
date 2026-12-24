mod daemon_stage;
mod task_client;
mod task_stage;

use artel_proto::AttentionReason;
use task_client::{client_with_the_project, created_task, only_attention_item};
use task_stage::{SCRIPTED_AGENT, TaskStage, events_named, names_of};

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const REMINDER: &str = "The turn ended without a ready signal. If the step is done, call \
                        `step_done`. If you cannot go on, call `blocked` with the reason. \
                        Otherwise continue the step.";

fn stage_with(scenario: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.write_workflow("feature", ONE_STEP);
    stage
}

#[tokio::test]
async fn agent_with_connected_tools_is_reminded_once_before_the_step_waits_for_the_human() {
    let stage = stage_with("silent-turn");
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "no_ready_signal");
    let waiting = only_attention_item(&mut client).await;

    let names = names_of(&events);
    let counted = ["tools_connected", "turn_started", "turn_ended"]
        .map(|kind_name| events_named(&events, kind_name).len());
    assert_eq!(counted, [1, 2, 2], "{names:#?}");
    assert_eq!(stage.prompt_of_turn(SCRIPTED_AGENT, 2), REMINDER);
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 2);
    let [.., turn_ended, attention_raised] = &names[..] else {
        panic!("the journal is not empty: {names:#?}");
    };
    assert_eq!(
        (turn_ended.as_str(), attention_raised.as_str()),
        ("turn_ended", "attention_raised")
    );
    assert_eq!(waiting.reason, AttentionReason::NoReadySignal);
}

#[tokio::test]
async fn agent_without_tools_is_not_reminded_and_the_step_waits_for_the_human_at_once() {
    let stage = stage_with("single_turn");
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "no_ready_signal");
    let waiting = only_attention_item(&mut client).await;

    let names = names_of(&events);
    let counted = ["tools_connected", "turn_started", "turn_ended"]
        .map(|kind_name| events_named(&events, kind_name).len());
    assert_eq!(counted, [0, 1, 1], "{names:#?}");
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 1);
    assert_eq!(waiting.reason, AttentionReason::NoReadySignal);
}
