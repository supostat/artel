mod daemon_stage;
mod task_client;
mod task_stage;

use artel_proto::{
    AttentionOption, AttentionReason, ChosenAnswer, EventKind, MessageDelivery, OperatorClient,
    SignalSource, TaskAddress,
};
use task_client::{client_with_the_project, created_task, only_attention_item, soon};
use task_stage::{SCRIPTED_AGENT, TaskStage, attentions_raised, events_named, names_of};

const IMPLEMENT_WITH_A_CHECK_THEN_REVIEW: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["test -f feature.txt"]
base_gate = false

[[step]]
id = "review"
instruction = "Review the feature."
role = "review"
"#;

const ONE_STEP_WITH_A_CHECK: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["test -f feature.txt"]
base_gate = false
"#;

const BUILDER: &str = "builder";
const REVIEWER: &str = "reviewer";
const QUESTION: &str = "Where does the cursor live?";
const MESSAGE_THAT_UNBLOCKS: &str = "The database is up again";
const SUMMARY_OF_THE_STEP: &str = "The cursor lives in the body of the frame.";
const MESSAGE_DURING_THE_TURN: &str = "Keep one cursor per stream";
const NOTE_ABOUT_THE_DROPPED_SIGNAL: &str = "The step was signalled ready, but a message of the \
                                             human waited to be read, so the signal is dropped. \
                                             Act on the message; after that the step has to be \
                                             signalled ready again.";

fn stage_of_two_roles() -> TaskStage {
    let stage = TaskStage::with_agents(
        env!("CARGO_BIN_EXE_arteld"),
        &[(BUILDER, "agent-signals"), (REVIEWER, "single_turn")],
        "implement = [\"builder\"]\nreview = [\"reviewer\"]",
    );
    stage.write_workflow("feature", IMPLEMENT_WITH_A_CHECK_THEN_REVIEW);
    stage
}

async fn answer_the_question(stage: &TaskStage, client: &mut OperatorClient, task: &TaskAddress) {
    stage.events_with_attention(1, "agent_question");
    let question = only_attention_item(client).await;
    soon(client.answer_attention(task, question.number, ChosenAnswer::Option("2".to_owned())))
        .await
        .unwrap();
}

async fn release_the_blocked_step(
    stage: &TaskStage,
    client: &mut OperatorClient,
    task: &TaskAddress,
) {
    stage.events_with_attention(1, "blocked");
    soon(client.send_message(task, MESSAGE_THAT_UNBLOCKS, MessageDelivery::AfterTurn))
        .await
        .unwrap();
}

fn position_of(names: &[String], kind_name: &str) -> usize {
    names
        .iter()
        .position(|name| name == kind_name)
        .unwrap_or_else(|| panic!("no `{kind_name}` among {names:#?}"))
}

#[tokio::test]
async fn question_of_the_agent_waits_for_the_human_and_the_answer_comes_with_the_next_turn() {
    let stage = stage_of_two_roles();
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    let events_while_waiting = stage.events_with_attention(1, "agent_question");
    let question = only_attention_item(&mut client).await;
    soon(client.answer_attention(&task, question.number, ChosenAnswer::Option("2".to_owned())))
        .await
        .unwrap();
    stage.events_with_attention(1, "blocked");

    let names_while_waiting = names_of(&events_while_waiting);
    assert!(
        position_of(&names_while_waiting, "tools_connected")
            < position_of(&names_while_waiting, "turn_started"),
        "{names_while_waiting:#?}"
    );
    let [asked] = events_named(&events_while_waiting, "tool_ask")[..] else {
        panic!("one question was asked: {names_while_waiting:#?}");
    };
    assert_eq!(
        (
            asked.occurrence.turn,
            asked.occurrence.step.as_deref(),
            asked.occurrence.agent.as_deref(),
        ),
        (Some(1), Some("implement"), Some(BUILDER))
    );
    assert_eq!(
        asked.occurrence.kind,
        EventKind::ToolAsk {
            question: QUESTION.to_owned(),
            options: vec!["In the header".to_owned(), "In the body".to_owned()],
            recommended: Some("In the header".to_owned()),
            rationale: Some("The neighbouring stream keeps it there.".to_owned()),
        }
    );
    assert_eq!(stage.body_text(asked), r#"{"confidence":0.8}"#);
    let [answer_to_the_call] = events_named(&events_while_waiting, "agent_message")[..] else {
        panic!("the agent repeated one answer: {names_while_waiting:#?}");
    };
    assert_eq!(
        stage.body_text(answer_to_the_call),
        "tool ask answered: The question is passed to the human. End the turn: the answer comes \
         with the next turn."
    );
    assert_eq!(question.reason, AttentionReason::AgentQuestion);
    assert_eq!(question.step.as_deref(), Some("implement"));
    assert_eq!(question.question, QUESTION);
    assert_eq!(
        question.options,
        [
            AttentionOption {
                id: "1".to_owned(),
                label: "In the header".to_owned(),
            },
            AttentionOption {
                id: "2".to_owned(),
                label: "In the body".to_owned(),
            },
        ]
    );
    assert_eq!(question.recommended.as_deref(), Some("1"));
    assert_eq!(
        question.rationale.as_deref(),
        Some("The neighbouring stream keeps it there.")
    );
    assert_eq!(
        stage.prompt_of_turn(BUILDER, 2),
        format!("The human answered your question \"{QUESTION}\": In the body")
    );
}

#[tokio::test]
async fn blocked_agent_stops_the_step_until_the_human_writes() {
    let stage = stage_of_two_roles();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    answer_the_question(&stage, &mut client, &task).await;

    let events_while_blocked = stage.events_with_attention(1, "blocked");
    let blocked = only_attention_item(&mut client).await;
    soon(client.send_message(&task, MESSAGE_THAT_UNBLOCKS, MessageDelivery::AfterTurn))
        .await
        .unwrap();
    stage.events_with(1, "step_passed");

    let [reported] = events_named(&events_while_blocked, "tool_blocked")[..] else {
        panic!(
            "the agent reported once: {:#?}",
            names_of(&events_while_blocked)
        );
    };
    assert_eq!(
        (reported.occurrence.turn, &reported.occurrence.kind),
        (
            Some(2),
            &EventKind::ToolBlocked {
                reason: "The database is not reachable.".to_owned()
            }
        )
    );
    assert_eq!(blocked.reason, AttentionReason::Blocked);
    assert_eq!(
        blocked.question,
        "The agent cannot go on: The database is not reachable."
    );
    assert_eq!(
        events_named(&events_while_blocked, "gate_started"),
        Vec::<&_>::new()
    );
    assert_eq!(
        attentions_raised(&events_while_blocked, "no_ready_signal"),
        Vec::<&_>::new()
    );
    assert_eq!(stage.prompt_of_turn(BUILDER, 3), MESSAGE_THAT_UNBLOCKS);
}

#[tokio::test]
async fn step_done_of_the_agent_runs_the_gate_and_its_summary_briefs_the_next_session() {
    let stage = stage_of_two_roles();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    answer_the_question(&stage, &mut client, &task).await;
    release_the_blocked_step(&stage, &mut client, &task).await;

    let events = stage.events_with(4, "turn_ended");

    let names = names_of(&events);
    let [step_done] = events_named(&events, "tool_step_done")[..] else {
        panic!("the step was signalled once: {names:#?}");
    };
    assert_eq!(
        (
            step_done.occurrence.turn,
            step_done.occurrence.step.as_deref(),
            step_done.occurrence.agent.as_deref(),
        ),
        (Some(3), Some("implement"), Some(BUILDER))
    );
    assert_eq!(stage.body_text(step_done), SUMMARY_OF_THE_STEP);
    let [signalled] = events_named(&events, "ready_signalled")[..] else {
        panic!("one ready signal was given: {names:#?}");
    };
    assert_eq!(
        (signalled.occurrence.turn, &signalled.occurrence.kind),
        (
            Some(3),
            &EventKind::ReadySignalled {
                source: SignalSource::Agent
            }
        )
    );
    let order_of_the_signal_and_the_gate = [
        "tool_step_done",
        "ready_signalled",
        "gate_started",
        "gate_finished",
        "step_passed",
    ]
    .map(|kind_name| position_of(&names, kind_name));
    assert!(order_of_the_signal_and_the_gate.is_sorted(), "{names:#?}");
    assert_eq!(
        events_named(&events, "gate_finished")
            .into_iter()
            .map(|event| event.occurrence.kind.clone())
            .collect::<Vec<_>>(),
        [EventKind::GateFinished { passed: true }]
    );
    assert_eq!(
        attentions_raised(&events, "no_ready_signal"),
        Vec::<&_>::new()
    );
    let first_prompt_of_the_reviewer = stage.prompt_of_turn(REVIEWER, 1);
    assert!(
        first_prompt_of_the_reviewer.starts_with(&format!(
            "You continue a task that another session worked on.\n\n\
             Steps passed so far:\n\
             - `implement`: {SUMMARY_OF_THE_STEP}\n\n\
             Changes of the working copy since the task started:\n"
        )),
        "prompt: {first_prompt_of_the_reviewer}"
    );
}

#[tokio::test]
async fn step_done_in_a_turn_with_a_waiting_message_starts_no_gate() {
    let stage =
        TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "agent-signal-under-message");
    stage.write_workflow("feature", ONE_STEP_WITH_A_CHECK);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "permission");

    soon(client.send_message(&task, MESSAGE_DURING_THE_TURN, MessageDelivery::AfterTurn))
        .await
        .unwrap();
    let permission = only_attention_item(&mut client).await;
    soon(client.answer_attention(
        &task,
        permission.number,
        ChosenAnswer::Option("allow".to_owned()),
    ))
    .await
    .unwrap();
    let events = stage.events_with(1, "step_passed");

    let names = names_of(&events);
    let delivery = position_of(&names, "message_delivered");
    let counted_until_the_delivery =
        ["tool_step_done", "ready_signalled", "gate_started"].map(|kind_name| {
            names[..delivery]
                .iter()
                .filter(|name| *name == kind_name)
                .count()
        });
    assert_eq!(counted_until_the_delivery, [1, 1, 0], "{names:#?}");
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 2),
        format!("{NOTE_ABOUT_THE_DROPPED_SIGNAL}\n\n{MESSAGE_DURING_THE_TURN}")
    );
    let counted_after_the_delivery =
        ["tool_step_done", "ready_signalled", "gate_started"].map(|kind_name| {
            names[delivery..]
                .iter()
                .filter(|name| *name == kind_name)
                .count()
        });
    assert_eq!(counted_after_the_delivery, [1, 1, 1], "{names:#?}");
    let [gate_of_the_second_signal] = events_named(&events, "gate_started")[..] else {
        panic!("one gate ran: {names:#?}");
    };
    assert_eq!(gate_of_the_second_signal.occurrence.attempt, Some(1));
}
