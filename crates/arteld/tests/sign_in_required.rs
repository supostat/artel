mod daemon_stage;
mod task_client;
mod task_stage;

use artel_proto::{AttentionReason, ChosenAnswer, EventKind, ProviderFailure, TaskOutcome};
use task_client::{client_with_the_project, created_task, only_attention_item, soon};
use task_stage::{TaskStage, attentions_raised, events_named};

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

fn stage_with_a_signed_out_agent() -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "sign-in-required");
    stage.write_workflow("feature", ONE_STEP);
    stage
}

#[tokio::test]
async fn signed_out_agent_is_shown_after_one_turn_and_retry_goes_on_with_the_task() {
    let stage = stage_with_a_signed_out_agent();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;

    let events = stage.events_with_attention(1, "sign_in_required");
    let item = only_attention_item(&mut client).await;
    let shown = soon(client.show_task(&task)).await.unwrap();
    soon(client.answer_attention(&task, item.number, ChosenAnswer::Option("retry".to_owned())))
        .await
        .unwrap();
    let events_to_the_end = stage.events_with(1, "task_closed");

    let [interrupted] = events_named(&events, "turn_interrupted")[..] else {
        panic!("one turn was interrupted: {events:#?}");
    };
    assert_eq!(
        interrupted.occurrence.kind,
        EventKind::TurnInterrupted {
            failure: Some(ProviderFailure::SignInRequired),
            next_agent: None,
            next_turn_at: None,
        }
    );
    assert_eq!(item.reason, AttentionReason::SignInRequired);
    assert_eq!(
        item.question,
        "Agent `scripted` is signed out of its account. Sign in with its own command line, \
         then give the step another turn, or abandon the task?"
    );
    let answers: Vec<&str> = item
        .options
        .iter()
        .map(|option| option.id.as_str())
        .collect();
    assert_eq!(answers, ["retry", "abandon"]);
    let shown_failure = item.output.unwrap();
    assert_eq!(shown_failure, stage.body_text(interrupted));
    assert!(
        shown_failure.contains("Authentication required"),
        "{shown_failure}"
    );
    assert_eq!((shown.stalled, shown.last_turn), (None, 1));
    assert_eq!(events_named(&events_to_the_end, "turn_started").len(), 2);
    assert_eq!(
        attentions_raised(&events_to_the_end, "sign_in_required").len(),
        1
    );
}

#[tokio::test]
async fn abandon_closes_the_task_of_a_signed_out_agent() {
    let stage = stage_with_a_signed_out_agent();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "sign_in_required");
    let item = only_attention_item(&mut client).await;

    soon(client.answer_attention(
        &task,
        item.number,
        ChosenAnswer::Option("abandon".to_owned()),
    ))
    .await
    .unwrap();
    let events = stage.events_with(1, "task_closed");

    assert!(matches!(
        events_named(&events, "task_closed")[0].occurrence.kind,
        EventKind::TaskClosed {
            outcome: TaskOutcome::Abandoned,
            ..
        }
    ));
    assert_eq!(events_named(&events, "turn_started").len(), 1);
}
