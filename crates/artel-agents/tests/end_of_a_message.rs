mod agent_stage;

use std::time::Duration;

use agent_stage::{
    AgentStage, drafts_told_in, ended, message, next_draft, next_event, rest_of_the_turn,
};
use artel_agents::{AcpSession, SessionEvent};
use artel_proto::EventKind;
use tokio::time::timeout;

const PARTS_ARRIVE_WITHIN: Duration = Duration::from_millis(400);

async fn session_after_its_first_turn(stage: &AgentStage, scenario: &str) -> AcpSession {
    let mut session = stage
        .open(&stage.agent_playing(scenario), stage.setup())
        .await;
    session.prompt(3, "Run it in the background").unwrap();
    let first_turn = rest_of_the_turn(&mut session).await;
    assert_eq!(
        first_turn.last(),
        Some(&ended(3, "end_turn")),
        "{first_turn:?}"
    );
    session
}

#[tokio::test]
async fn parts_told_after_the_turn_are_one_late_message_once_the_agent_is_silent() {
    let stage = AgentStage::new();
    let mut session = session_after_its_first_turn(&stage, "words-after-the-turn").await;

    let event = next_event(&mut session).await;

    let SessionEvent::Draft(draft) = event else {
        panic!("expected a draft, got {event:?}");
    };
    assert_eq!(draft.occurrence.kind, EventKind::AgentMessage);
    assert_eq!(draft.occurrence.turn, Some(3));
    assert!(draft.came_late);
    assert_eq!(
        draft.body.as_deref(),
        Some("The background command has finished")
    );
}

#[tokio::test]
async fn message_told_after_the_turn_stays_with_it_when_the_next_turn_begins() {
    let stage = AgentStage::new();
    let mut session = session_after_its_first_turn(&stage, "words-after-the-turn").await;
    let before_the_agent_is_silent = timeout(PARTS_ARRIVE_WITHIN, session.next_event()).await;

    session.prompt(4, "Go on").unwrap();
    let events = rest_of_the_turn(&mut session).await;

    assert!(
        before_the_agent_is_silent.is_err(),
        "{before_the_agent_is_silent:?}"
    );
    assert_eq!(
        drafts_told_in(&events),
        [
            message(3, "The background command has finished"),
            message(4, "Working on"),
        ]
    );
}

#[tokio::test]
async fn message_told_after_the_turn_goes_before_the_next_update_and_before_the_end_of_the_agent() {
    let stage = AgentStage::new();
    let mut session =
        session_after_its_first_turn(&stage, "words-between-other-updates-after-the-turn").await;

    let first_message = next_draft(&mut session).await;
    let (turn_of_the_call, call, _) = next_draft(&mut session).await;
    let second_message = next_draft(&mut session).await;
    let end = next_event(&mut session).await;

    assert_eq!(first_message, message(3, "The command has finished"));
    assert_eq!(turn_of_the_call, Some(3));
    assert!(matches!(call, EventKind::ToolCall { .. }), "{call:?}");
    assert_eq!(second_message, message(3, "All tests have passed"));
    assert!(matches!(end, SessionEvent::Closed { .. }), "{end:?}");
}

#[tokio::test]
async fn silence_inside_a_turn_does_not_split_the_message() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(
            &stage.agent_playing("pause-inside-a-message"),
            stage.setup(),
        )
        .await;

    session.prompt(1, "Answer").unwrap();
    let events = rest_of_the_turn(&mut session).await;

    assert_eq!(
        drafts_told_in(&events),
        [message(1, "Looking at the notes and writing the answer")]
    );
}
