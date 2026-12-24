mod daemon_stage;
mod task_client;
mod task_stage;

use artel_proto::{ChosenAnswer, EventKind, ListedMessage, MessageDelivery, OperatorClient};
use task_client::{client_with_the_project, created_task, only_attention_item, refusal_of, soon};
use task_stage::{SCRIPTED_AGENT, TaskStage, attentions_raised, events_named, names_of};

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const ONE_STEP_WITH_A_QUICK_CHECK: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["true"]
"#;

const NOTE_ABOUT_THE_DROPPED_SIGNAL: &str = "The step was signalled ready, but a message of the \
                                             human waited to be read, so the signal is dropped. \
                                             Act on the message; after that the step has to be \
                                             signalled ready again.";

const MESSAGE_AS_FIRST_WRITTEN: &str = "Keep a cursor";
const MESSAGE_AS_EDITED: &str = "Keep one cursor per subscriber";
const URGENT_MESSAGE: &str = "Stop, the plan changed";

fn stage() -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "message-during-turn");
    stage.write_workflow("feature", ONE_STEP);
    stage
}

async fn let_the_first_turn_end(client: &mut OperatorClient, stage: &TaskStage) {
    stage.events_with_attention(1, "permission");
    let request = only_attention_item(client).await;
    soon(client.answer_attention(
        &artel_proto::TaskAddress {
            project: request.project,
            task: request.task,
        },
        request.number,
        ChosenAnswer::Option("allow".to_owned()),
    ))
    .await
    .unwrap();
}

#[tokio::test]
async fn message_for_after_the_turn_is_edited_in_the_queue_and_goes_out_when_the_turn_ends() {
    let stage = stage();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "permission");

    let queued =
        soon(client.send_message(&task, MESSAGE_AS_FIRST_WRITTEN, MessageDelivery::AfterTurn))
            .await
            .unwrap();
    let unwanted = soon(client.send_message(&task, "Forget this one", MessageDelivery::AfterTurn))
        .await
        .unwrap();
    let queue_of_two = soon(client.list_queue(&task)).await.unwrap();
    let queue_after_the_edit = soon(client.edit_message(&task, queued.number, MESSAGE_AS_EDITED))
        .await
        .unwrap();
    let queue_after_the_removal = soon(client.remove_message(&task, unwanted.number))
        .await
        .unwrap();
    let turns_while_the_message_waits = stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap();
    let_the_first_turn_end(&mut client, &stage).await;
    let events = stage.events_with(1, "message_delivered");
    let queue_after_the_delivery = soon(client.list_queue(&task)).await.unwrap();

    assert_eq!(
        queued,
        ListedMessage {
            number: queued.number,
            delivery: MessageDelivery::AfterTurn,
            text: MESSAGE_AS_FIRST_WRITTEN.to_owned(),
        }
    );
    assert_eq!(queue_of_two, [queued.clone(), unwanted.clone()]);
    let edited = ListedMessage {
        text: MESSAGE_AS_EDITED.to_owned(),
        ..queued.clone()
    };
    assert_eq!(queue_after_the_edit, [edited.clone(), unwanted.clone()]);
    assert_eq!(queue_after_the_removal, [edited]);
    assert_eq!(turns_while_the_message_waits, 1);
    assert_eq!(queue_after_the_delivery, []);
    assert_eq!(stage.prompt_of_turn(SCRIPTED_AGENT, 2), MESSAGE_AS_EDITED);
    let [queued_event, _] = events_named(&events, "message_queued")[..] else {
        panic!("two messages were queued: {:#?}", names_of(&events));
    };
    assert_eq!(queued_event.sequence_number, queued.number);
    assert_eq!(stage.body_text(queued_event), MESSAGE_AS_FIRST_WRITTEN);
    let [edited_event] = events_named(&events, "message_edited")[..] else {
        panic!("one message was edited: {:#?}", names_of(&events));
    };
    assert_eq!(
        edited_event.occurrence.kind,
        EventKind::MessageEdited {
            message: queued.number
        }
    );
    assert_eq!(stage.body_text(edited_event), MESSAGE_AS_EDITED);
    assert_eq!(
        events_named(&events, "message_removed")
            .into_iter()
            .map(|event| event.occurrence.kind.clone())
            .collect::<Vec<_>>(),
        [EventKind::MessageRemoved {
            message: unwanted.number
        }]
    );
    let [delivered] = events_named(&events, "message_delivered")[..] else {
        panic!("one message was delivered: {:#?}", names_of(&events));
    };
    assert_eq!(
        (delivered.occurrence.turn, &delivered.occurrence.kind),
        (
            Some(2),
            &EventKind::MessageDelivered {
                message: queued.number
            }
        )
    );
    assert_eq!(
        attentions_raised(&events, "no_ready_signal"),
        Vec::<&_>::new()
    );
}

#[tokio::test]
async fn message_for_now_cancels_the_running_turn_and_the_next_turn_carries_it() {
    let stage = stage();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "permission");
    soon(client.send_message(&task, MESSAGE_AS_EDITED, MessageDelivery::AfterTurn))
        .await
        .unwrap();
    let_the_first_turn_end(&mut client, &stage).await;
    stage.events_with(1, "tool_call");

    let urgent = soon(client.send_message(&task, URGENT_MESSAGE, MessageDelivery::Now))
        .await
        .unwrap();
    let events = stage.events_with_attention(1, "no_ready_signal");

    assert_eq!(urgent.delivery, MessageDelivery::Now);
    assert_eq!(stage.prompt_of_turn(SCRIPTED_AGENT, 3), URGENT_MESSAGE);
    let names = names_of(&events);
    let position_of_the_urgent_message = events
        .iter()
        .position(|event| event.sequence_number == urgent.number)
        .unwrap();
    assert_eq!(
        names[position_of_the_urgent_message..]
            .iter()
            .filter(|name| name.as_str() != "attention_raised")
            .map(String::as_str)
            .collect::<Vec<_>>(),
        [
            "message_queued",
            "turn_stopped",
            "turn_ended",
            "checkpoint_saved",
            "turn_started",
            "message_delivered",
            "agent_message",
            "turn_ended",
        ]
    );
    let [_, cancelled_turn, _] = events_named(&events, "turn_ended")[..] else {
        panic!("three turns ended: {names:#?}");
    };
    assert_eq!(
        (
            cancelled_turn.occurrence.turn,
            &cancelled_turn.occurrence.kind
        ),
        (
            Some(2),
            &EventKind::TurnEnded {
                stop_reason: "cancelled".to_owned()
            }
        )
    );
    let said_before_the_cancel = events
        .iter()
        .find(|event| {
            event.occurrence.kind == EventKind::AgentMessage
                && stage.body_text(event) == "Took the message"
        })
        .unwrap();
    assert_eq!(said_before_the_cancel.occurrence.turn, Some(2));
    assert_eq!(
        said_before_the_cancel.occurrence.step.as_deref(),
        Some("implement")
    );
    let [delivered_after_the_turn, delivered_now] = events_named(&events, "message_delivered")[..]
    else {
        panic!("two messages were delivered: {names:#?}");
    };
    assert_eq!(delivered_after_the_turn.occurrence.turn, Some(2));
    assert_eq!(
        (
            delivered_now.occurrence.turn,
            &delivered_now.occurrence.kind
        ),
        (
            Some(3),
            &EventKind::MessageDelivered {
                message: urgent.number
            }
        )
    );
    assert_eq!(events_named(&events, "session_opened").len(), 1);
    assert_eq!(events_named(&events, "agent_started").len(), 1);
}

#[tokio::test]
async fn message_without_a_text_and_a_change_of_a_sent_message_are_refused() {
    let stage = stage();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "permission");
    let queued = soon(client.send_message(&task, MESSAGE_AS_EDITED, MessageDelivery::AfterTurn))
        .await
        .unwrap();
    let_the_first_turn_end(&mut client, &stage).await;
    stage.events_with(1, "message_delivered");

    let empty_message = soon(client.send_message(&task, " \n", MessageDelivery::AfterTurn)).await;
    let edit_to_nothing = soon(client.edit_message(&task, queued.number, "")).await;
    let edit_of_a_sent_message = soon(client.edit_message(&task, queued.number, "Too late")).await;
    let removal_of_a_sent_message = soon(client.remove_message(&task, queued.number)).await;

    assert_eq!(refusal_of(empty_message), "the text of a message is empty");
    assert_eq!(
        refusal_of(edit_to_nothing),
        "the text of a message is empty"
    );
    let not_in_the_queue = format!(
        "task 1 has no unsent message {} in its queue",
        queued.number
    );
    assert_eq!(refusal_of(edit_of_a_sent_message), not_in_the_queue);
    assert_eq!(refusal_of(removal_of_a_sent_message), not_in_the_queue);
}

#[tokio::test]
async fn ready_signal_gives_way_to_a_waiting_message_and_is_refused_while_the_message_waits() {
    let stage = stage();
    stage.write_workflow("feature", ONE_STEP_WITH_A_QUICK_CHECK);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "permission");
    soon(client.signal_ready(&task)).await.unwrap();
    soon(client.send_message(&task, MESSAGE_AS_EDITED, MessageDelivery::AfterTurn))
        .await
        .unwrap();

    let signal_while_the_message_waits = soon(client.signal_ready(&task)).await;
    let_the_first_turn_end(&mut client, &stage).await;
    let events = stage.events_with(1, "tool_call");
    let shown = soon(client.show_task(&task)).await.unwrap();

    assert_eq!(
        refusal_of(signal_while_the_message_waits),
        "task 1 holds unsent messages in its queue (1): \
         the agent reads them before the step goes on, or remove them"
    );
    assert_eq!(events_named(&events, "ready_signalled").len(), 1);
    assert_eq!(events_named(&events, "gate_started"), Vec::<&_>::new());
    assert_eq!(shown.outcome, None);
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 2),
        format!("{NOTE_ABOUT_THE_DROPPED_SIGNAL}\n\n{MESSAGE_AS_EDITED}")
    );
}
