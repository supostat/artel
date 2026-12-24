mod agent_stage;

use agent_stage::{AgentStage, drafts_told_in, ended, message, rest_of_the_turn};
use artel_agents::SessionSetup;
use artel_proto::EventKind;

#[tokio::test]
async fn a_loaded_session_brings_no_events_of_its_history() {
    let stage = AgentStage::new();
    let agent = stage.agent_playing("loadable_session");
    let mut first_process = stage.open(&agent, stage.setup()).await;
    first_process.prompt(1, "Question one").unwrap();
    rest_of_the_turn(&mut first_process).await;
    let session = first_process.id().to_owned();
    drop(first_process);

    let mut second_process = stage
        .open(
            &agent,
            SessionSetup {
                previous_session: Some(session.clone()),
                ..stage.setup()
            },
        )
        .await;
    second_process.prompt(2, "Question two").unwrap();
    let turn = rest_of_the_turn(&mut second_process).await;

    assert!(second_process.was_loaded());
    assert_eq!(second_process.id(), session);
    assert!(second_process.capabilities().load_session);
    assert_eq!(
        second_process
            .opening_drafts()
            .last()
            .map(|draft| &draft.occurrence.kind),
        Some(&EventKind::SessionLoaded { session })
    );
    assert_eq!(drafts_told_in(&turn), vec![message(2, "Answer two")]);
    assert_eq!(turn.last(), Some(&ended(2, "end_turn")));
}

#[tokio::test]
async fn an_agent_that_cannot_load_sessions_gets_a_new_session() {
    let stage = AgentStage::new();
    let agent = stage.agent_playing("three_turns");
    let mut first_process = stage.open(&agent, stage.setup()).await;
    first_process.prompt(1, "Question one").unwrap();
    rest_of_the_turn(&mut first_process).await;
    let first_session = first_process.id().to_owned();
    drop(first_process);

    let mut second_process = stage
        .open(
            &agent,
            SessionSetup {
                previous_session: Some(first_session.clone()),
                ..stage.setup()
            },
        )
        .await;
    second_process.prompt(2, "Question two").unwrap();
    let turn = rest_of_the_turn(&mut second_process).await;

    assert!(!second_process.was_loaded());
    assert_ne!(second_process.id(), first_session);
    assert!(
        second_process
            .opening_drafts()
            .iter()
            .all(|draft| !matches!(draft.occurrence.kind, EventKind::SessionLoaded { .. }))
    );
    assert_eq!(drafts_told_in(&turn), vec![message(2, "Turn two")]);
}

#[tokio::test]
async fn an_agent_that_refuses_to_load_the_session_gets_a_new_session() {
    let stage = AgentStage::new();
    let agent = stage.agent_playing("loadable_session");

    let mut session = stage
        .open(
            &agent,
            SessionSetup {
                previous_session: Some("session-9".to_owned()),
                ..stage.setup()
            },
        )
        .await;
    session.prompt(1, "Question one").unwrap();
    let turn = rest_of_the_turn(&mut session).await;

    assert!(!session.was_loaded());
    assert_eq!(session.id(), "session-1");
    assert!(session.capabilities().load_session);
    assert!(
        session
            .opening_drafts()
            .iter()
            .all(|draft| !matches!(draft.occurrence.kind, EventKind::SessionLoaded { .. }))
    );
    assert_eq!(turn.last(), Some(&ended(1, "end_turn")));
}
