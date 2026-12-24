mod agent_stage;

use std::time::Duration;

use agent_stage::{
    AgentStage, drafts_told_in, ended, message, next_draft, next_event, rest_of_the_turn,
};
use artel_agents::{SessionError, SessionEvent};
use artel_proto::EventKind;

#[tokio::test]
async fn cancel_ends_the_turn_as_cancelled_and_a_late_update_carries_the_number_of_the_stopped_turn()
 {
    let stage = AgentStage::new();
    let mut session = stage
        .open(&stage.agent_playing("cancelled_turn"), stage.setup())
        .await;
    session.prompt(7, "Build it").unwrap();
    let before_the_cancel = [
        next_draft(&mut session).await,
        next_draft(&mut session).await,
    ];

    session.cancel().unwrap();
    let after_the_cancel = rest_of_the_turn(&mut session).await;

    assert_eq!(before_the_cancel[0], message(7, "Working"));
    assert!(
        matches!(&before_the_cancel[1], (Some(7), EventKind::ToolCall { call, .. }, _) if call == "build-1"),
        "unexpected draft before the cancel: {:?}",
        before_the_cancel[1]
    );
    assert_eq!(
        drafts_told_in(&after_the_cancel),
        vec![message(7, "Sent after the cancel")]
    );
    assert_eq!(after_the_cancel.last(), Some(&ended(7, "cancelled")));
}

#[tokio::test]
async fn the_turn_after_a_cancelled_one_carries_its_own_number() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(&stage.agent_playing("cancelled_turn"), stage.setup())
        .await;
    session.prompt(7, "Build it").unwrap();
    next_draft(&mut session).await;
    next_draft(&mut session).await;
    session.cancel().unwrap();
    rest_of_the_turn(&mut session).await;

    session.prompt(8, "Go on").unwrap();
    let next_turn = rest_of_the_turn(&mut session).await;

    assert_eq!(drafts_told_in(&next_turn), vec![message(8, "Next turn")]);
    assert_eq!(next_turn.last(), Some(&ended(8, "end_turn")));
}

#[tokio::test]
async fn cancel_answers_cancelled_to_the_permission_request_left_with_the_human() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(&stage.agent_playing("permission"), stage.setup())
        .await;
    session.prompt(2, "Edit the notes").unwrap();
    let asked = next_event(&mut session).await;

    session.cancel().unwrap();
    let after_the_cancel = rest_of_the_turn(&mut session).await;
    let late_decision = session.decide_permission("edit-1", "allow");

    assert!(
        matches!(&asked, SessionEvent::PermissionRequested { turn: 2, request } if request.request == "edit-1"),
        "unexpected event before the cancel: {asked:?}"
    );
    assert_eq!(
        drafts_told_in(&after_the_cancel),
        vec![message(2, "permission edit-1: cancelled")]
    );
    assert_eq!(after_the_cancel.last(), Some(&ended(2, "cancelled")));
    assert!(
        matches!(&late_decision, Err(SessionError::PermissionRequestNotOpen { request }) if request == "edit-1"),
        "unexpected outcome of the late decision: {late_decision:?}"
    );
}

#[tokio::test]
async fn a_permission_request_read_after_the_cancel_is_answered_cancelled_without_the_human() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(
            &stage.agent_playing("permission_after_command"),
            stage.setup(),
        )
        .await;
    session.prompt(2, "Edit the notes").unwrap();
    while !stage.copy().join("command-finished").exists() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;

    session.cancel().unwrap();
    let turn = rest_of_the_turn(&mut session).await;

    let messages: Vec<_> = drafts_told_in(&turn)
        .into_iter()
        .filter(|(_, kind, _)| *kind == EventKind::AgentMessage)
        .collect();
    assert!(
        turn.iter()
            .all(|event| !matches!(event, SessionEvent::PermissionRequested { .. })),
        "the request reached the human: {turn:?}"
    );
    assert_eq!(messages, vec![message(2, "permission edit-1: cancelled")]);
    assert_eq!(turn.last(), Some(&ended(2, "cancelled")));
}

#[tokio::test]
async fn a_prompt_during_an_open_turn_is_refused() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(&stage.agent_playing("hold"), stage.setup())
        .await;
    session.prompt(1, "Hold on").unwrap();

    let second_prompt = session.prompt(2, "And this");
    session.cancel().unwrap();
    let turn = rest_of_the_turn(&mut session).await;

    assert!(
        matches!(second_prompt, Err(SessionError::TurnInProgress { turn: 1 })),
        "unexpected outcome of the second prompt: {second_prompt:?}"
    );
    assert_eq!(turn.last(), Some(&ended(1, "cancelled")));
}

#[tokio::test]
async fn cancel_without_an_open_turn_leaves_the_next_turn_alone() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(&stage.agent_playing("single_turn"), stage.setup())
        .await;

    session.cancel().unwrap();
    session.prompt(1, "Answer").unwrap();
    let turn = rest_of_the_turn(&mut session).await;

    assert_eq!(drafts_told_in(&turn), vec![message(1, "The only turn")]);
    assert_eq!(turn.last(), Some(&ended(1, "end_turn")));
}

#[tokio::test]
async fn only_the_updates_that_come_after_the_cancel_are_marked_late() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(&stage.agent_playing("cancelled_turn"), stage.setup())
        .await;
    session.prompt(7, "Build it").unwrap();
    let before_the_cancel = [
        next_event(&mut session).await,
        next_event(&mut session).await,
    ];

    session.cancel().unwrap();
    let after_the_cancel = rest_of_the_turn(&mut session).await;

    assert_eq!(
        lateness_of_the_drafts_in(&before_the_cancel),
        [false, false]
    );
    assert_eq!(lateness_of_the_drafts_in(&after_the_cancel), [true]);
}

#[tokio::test]
async fn text_the_agent_said_before_the_cancel_is_told_on_time() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(&stage.agent_playing("hold"), stage.setup())
        .await;
    session.prompt(1, "Hold on").unwrap();
    let nothing_is_told_while_the_message_may_grow =
        tokio::time::timeout(Duration::from_secs(1), session.next_event()).await;

    session.cancel().unwrap();
    let turn = rest_of_the_turn(&mut session).await;

    assert!(nothing_is_told_while_the_message_may_grow.is_err());
    assert_eq!(drafts_told_in(&turn), vec![message(1, "Holding")]);
    assert_eq!(lateness_of_the_drafts_in(&turn), [false]);
}

fn lateness_of_the_drafts_in(events: &[SessionEvent]) -> Vec<bool> {
    events
        .iter()
        .filter_map(|event| match event {
            SessionEvent::Draft(draft) => Some(draft.came_late),
            _ => None,
        })
        .collect()
}
