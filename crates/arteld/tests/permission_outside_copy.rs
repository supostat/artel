mod daemon_stage;
mod task_client;
mod task_stage;

use artel_proto::{AttentionOption, AttentionReason, ChosenAnswer, EventKind};
use task_client::{client_with_the_project, created_task, only_attention_item, refusal_of, soon};
use task_stage::{SCRIPTED_AGENT, TaskStage, attentions_raised, events_named, names_of};

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Edit the file next to the copy."
"#;

fn stage() -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "permission-outside");
    stage.write_workflow("feature", ONE_STEP);
    stage
}

#[tokio::test]
async fn request_for_a_path_outside_the_copy_waits_for_the_human_and_the_answer_reaches_the_agent()
{
    let stage = stage();
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    let events_while_waiting = stage.events_with_attention(1, "permission");
    let request = only_attention_item(&mut client).await;

    let [attention_raised] = attentions_raised(&events_while_waiting, "permission")[..] else {
        panic!("one item is raised");
    };
    assert_eq!(request.number, attention_raised.sequence_number);
    assert_eq!(request.reason, AttentionReason::Permission);
    assert_eq!(request.step.as_deref(), Some("implement"));
    assert_eq!(
        request.question,
        format!(
            "Edit outside.txt next to the copy: {}",
            stage.copy_directory().join("../outside.txt").display()
        )
    );
    assert_eq!(
        request.options,
        [
            AttentionOption {
                id: "allow".to_owned(),
                label: "Allow once".to_owned(),
            },
            AttentionOption {
                id: "reject".to_owned(),
                label: "Reject".to_owned(),
            },
        ]
    );
    assert_eq!(
        events_named(&events_while_waiting, "turn_ended"),
        Vec::<&_>::new()
    );
    assert_eq!(
        events_named(&events_while_waiting, "agent_message"),
        Vec::<&_>::new()
    );
    assert_eq!(
        refusal_of(
            soon(client.answer_attention(
                &task,
                request.number,
                ChosenAnswer::Option("always".to_owned())
            ))
            .await
        ),
        format!("item {} of task 1 has no option `always`", request.number)
    );

    soon(client.answer_attention(
        &task,
        request.number,
        ChosenAnswer::Option("allow".to_owned()),
    ))
    .await
    .unwrap();
    let events = stage.events_with(1, "turn_ended");

    let [permission_decided] = events_named(&events, "permission_decided")[..] else {
        panic!("one decision is written: {:#?}", names_of(&events));
    };
    assert_eq!(
        permission_decided.occurrence.kind,
        EventKind::PermissionDecided {
            request: "edit-outside".to_owned(),
            option: "allow".to_owned(),
        }
    );
    let said_by_the_agent: String = events_named(&events, "agent_message")
        .into_iter()
        .map(|agent_message| stage.body_text(agent_message))
        .collect();
    assert_eq!(
        said_by_the_agent,
        "permission edit-outside: allowAfter the permission"
    );
    let [turn_ended] = events_named(&events, "turn_ended")[..] else {
        panic!("the turn ended once: {:#?}", names_of(&events));
    };
    assert_eq!(
        turn_ended.occurrence.kind,
        EventKind::TurnEnded {
            stop_reason: "end_turn".to_owned()
        }
    );
}

#[tokio::test]
async fn stopped_turn_that_waits_for_a_permission_ends_cancelled_and_the_step_stays_current() {
    let stage = stage();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "permission");

    let stopped = soon(client.stop_task(&task)).await.unwrap();
    let events = stage.events_with(1, "turn_ended");

    assert_eq!(stopped.step.as_deref(), Some("implement"));
    let names = names_of(&events);
    let position_of = |kind_name: &str| names.iter().position(|name| name == kind_name).unwrap();
    assert!(position_of("turn_stopped") < position_of("turn_ended"));
    let [turn_ended] = events_named(&events, "turn_ended")[..] else {
        panic!("the turn ended once: {names:#?}");
    };
    assert_eq!(
        turn_ended.occurrence.kind,
        EventKind::TurnEnded {
            stop_reason: "cancelled".to_owned()
        }
    );
    assert_eq!(
        events_named(&events, "permission_decided"),
        Vec::<&_>::new()
    );
    assert_eq!(soon(client.list_attention()).await.unwrap(), []);
    let shown = soon(client.show_task(&task)).await.unwrap();
    assert_eq!((shown.outcome, shown.last_turn), (None, 1));
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 1);
}
