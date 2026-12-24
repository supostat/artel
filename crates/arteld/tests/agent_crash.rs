mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::{AttentionReason, ChosenAnswer, Event, EventKind, MessageDelivery};
use task_client::{client_with_the_project, created_task, only_attention_item, soon};
use task_stage::{SCRIPTED_AGENT, TaskStage, events_named, names_of, process_is_alive, wait_until};

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const NOTE_ABOUT_THE_INTERRUPTION: &str = "The previous turn was interrupted before it finished. \
                                           Continue the step.\n\nTask: Add the cursor\n\n\
                                           Implement the feature.";

const AGENT_THAT_ENDS_RIGHT_AFTER_IT_OPENED_A_SESSION: &str = r#"
answer() {
  read -r request
  number=$(printf '%s' "$request" | sed -E 's/.*"id":("[^"]*"|[0-9]+).*/\1/')
  printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$number" "$1"
}
answer '{"protocolVersion":1,"agentCapabilities":{}}'
answer '{"sessionId":"session-1"}'
"#;

fn stage_playing(scenario: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.write_workflow("feature", ONE_STEP);
    stage
}

fn names_after_the_first_interruption(events: &[Event]) -> Vec<String> {
    names_of(events)
        .into_iter()
        .skip_while(|name| name != "turn_interrupted")
        .collect()
}

fn sessions_opened(events: &[Event]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::SessionOpened { session } => Some(session.as_str()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn agent_that_loads_sessions_continues_its_session_after_a_crash() {
    let stage = stage_playing("crash-mid-turn");
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with(1, "task_closed");

    let names = names_after_the_first_interruption(&events);
    assert_eq!(
        names[..6],
        [
            "turn_interrupted",
            "agent_started",
            "agent_capabilities",
            "session_loaded",
            "session_opened",
            "tools_connected",
        ],
        "{names:#?}"
    );
    assert_eq!(sessions_opened(&events), ["session-1", "session-1"]);
    assert_eq!(events_named(&events, "turn_started").len(), 2);
    assert_eq!(events_named(&events, "attention_raised"), Vec::<&_>::new());
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 2),
        NOTE_ABOUT_THE_INTERRUPTION
    );
}

#[tokio::test]
async fn agent_that_cannot_load_sessions_gets_a_new_session_with_a_briefing_after_a_crash() {
    let stage = stage_playing("crash-mid-turn-without-load");
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with(1, "task_closed");

    let [interrupted] = events_named(&events, "turn_interrupted")[..] else {
        panic!("one turn was interrupted: {:#?}", names_of(&events));
    };
    assert_eq!(interrupted.occurrence.turn, Some(1));
    assert_eq!(
        stage.body_text(interrupted),
        "the agent closed the connection"
    );
    assert_eq!(sessions_opened(&events), ["session-1", "session-2"]);
    let prompt = stage.prompt_of_turn(SCRIPTED_AGENT, 2);
    assert!(
        prompt.starts_with("You continue a task that another session worked on.")
            && prompt.contains("+cursor")
            && prompt.ends_with(&format!("\n\n{NOTE_ABOUT_THE_INTERRUPTION}")),
        "prompt: {prompt}"
    );
}

#[tokio::test]
async fn new_session_after_a_crash_gets_the_message_that_the_crashed_turn_carried() {
    let stage = stage_playing("crash-after-a-message");
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "permission");
    let request = only_attention_item(&mut client).await;
    soon(client.send_message(
        &task,
        "Keep one cursor per subscriber",
        MessageDelivery::AfterTurn,
    ))
    .await
    .unwrap();

    soon(client.answer_attention(
        &task,
        request.number,
        ChosenAnswer::Option("allow".to_owned()),
    ))
    .await
    .unwrap();
    let events = stage.events_with(1, "task_closed");

    assert_eq!(events_named(&events, "turn_interrupted").len(), 1);
    assert_eq!(sessions_opened(&events), ["session-1", "session-2"]);
    let prompt = stage.prompt_of_turn(SCRIPTED_AGENT, 3);
    assert!(
        prompt.ends_with(&format!(
            "{NOTE_ABOUT_THE_INTERRUPTION}\n\n\
             The interrupted turn began with these words of the human. \
             Act on what is not done yet.\n\nKeep one cursor per subscriber"
        )),
        "prompt: {prompt}"
    );
}

#[tokio::test]
async fn third_crash_in_a_row_is_shown_to_the_human_and_retry_gives_another_turn() {
    let stage = stage_playing("crash-three-times");
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "turns_keep_failing");
    let item = only_attention_item(&mut client).await;
    let shown = soon(client.show_task(&task)).await.unwrap();

    assert_eq!(events_named(&events, "turn_interrupted").len(), 3);
    assert_eq!(item.reason, AttentionReason::TurnsKeepFailing);
    assert_eq!(
        item.question,
        "The turns of the agent keep failing: 3 in a row. \
         Give the step another turn or abandon the task?"
    );
    let answers: Vec<&str> = item
        .options
        .iter()
        .map(|option| option.id.as_str())
        .collect();
    assert_eq!(answers, ["retry", "abandon"]);
    assert_eq!(
        item.output.as_deref(),
        Some("the agent closed the connection")
    );
    assert_eq!((shown.stalled, shown.last_turn), (None, 3));

    soon(client.answer_attention(&task, item.number, ChosenAnswer::Option("retry".to_owned())))
        .await
        .unwrap();
    let events = stage.events_with(1, "task_closed");

    assert_eq!(events_named(&events, "turn_started").len(), 4);
}

#[tokio::test]
async fn ended_agent_whose_connection_its_child_holds_is_found_by_the_idle_timeout() {
    let stage = stage_playing("crash-mid-turn-without-load");
    let children = stage.root().join("children.pids");
    stage.start_the_agent_by_shell(&format!(
        "sleep 600 & echo $! >> '{}'; exec {}",
        children.display(),
        stage.shell_command_playing("crash-mid-turn-without-load")
    ));
    stage.write_project_config("idle_timeout = \"1s\"\n");
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with(1, "task_closed");

    let [interrupted] = events_named(&events, "turn_interrupted")[..] else {
        panic!("one turn was interrupted: {:#?}", names_of(&events));
    };
    assert_eq!(
        stage.body_text(interrupted),
        "the agent process has ended while another process kept its connection open"
    );
    let pids: Vec<u32> = fs::read_to_string(children)
        .unwrap()
        .lines()
        .map(|pid| pid.parse().unwrap())
        .collect();
    assert_eq!(pids.len(), 2);
    wait_until("the children of both agents to end", || {
        pids.iter().all(|pid| !process_is_alive(*pid))
    });
}

#[tokio::test]
async fn agent_that_ends_before_its_first_turn_is_shown_to_the_human_and_not_started_forever() {
    let stage = stage_playing("single_turn");
    stage.start_the_agent_by_shell(AGENT_THAT_ENDS_RIGHT_AFTER_IT_OPENED_A_SESSION);
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "no_agent_engaged");
    let item = only_attention_item(&mut client).await;
    let shown = soon(client.show_task(&task)).await.unwrap();

    assert_eq!(events_named(&events, "agent_started").len(), 1);
    assert_eq!(events_named(&events, "turn_started"), Vec::<&_>::new());
    assert_eq!(
        item.question,
        "The step has no agent to work on it: agent `scripted` ended before its first turn. \
         Try again or abandon the task?"
    );
    assert_eq!(
        item.output.as_deref(),
        Some("the agent closed the connection")
    );
    assert_eq!((shown.stalled, shown.last_turn), (None, 0));
}
