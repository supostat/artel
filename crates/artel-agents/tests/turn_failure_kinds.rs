mod agent_stage;

use agent_stage::{AgentStage, drafts_told_in, ended, message, next_event, rest_of_the_turn};
use artel_agents::SessionEvent;
use artel_proto::ProviderFailure;

#[tokio::test]
async fn code_and_error_kind_tell_the_failure_and_the_text_is_kept() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(
            &stage.agent_playing("failures-of-every-kind"),
            stage.setup(),
        )
        .await;

    for (turn, (failure, provider_failure)) in (1..).zip([
        (
            "Authentication required",
            Some(ProviderFailure::SignInRequired),
        ),
        (
            "Authentication required: {\n  \"errorKind\": \"authentication_failed\"\n}",
            Some(ProviderFailure::SignInRequired),
        ),
        (
            "API Error: Connection refused: {\n  \"errorKind\": \"server_error\"\n}",
            Some(ProviderFailure::ProviderUnavailable),
        ),
        (
            "API Error: Overloaded: {\n  \"errorKind\": \"overloaded\"\n}",
            Some(ProviderFailure::ProviderUnavailable),
        ),
        (
            "API Error: 403 Forbidden: {\n  \"errorKind\": \"authentication_failed\"\n}",
            None,
        ),
        (
            "API Error: Rate limited: {\n  \"errorKind\": \"rate_limit\"\n}",
            None,
        ),
        ("Quota exceeded", None),
        ("The network server_error is only in the text", None),
    ]) {
        session.prompt(turn, "Work").unwrap();

        assert_eq!(
            next_event(&mut session).await,
            SessionEvent::TurnFailed {
                turn,
                failure: failure.to_owned(),
                provider_failure,
            }
        );
    }
}

#[tokio::test]
async fn session_takes_the_next_turn_after_a_failure_of_the_provider() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(&stage.agent_playing("failed-turns"), stage.setup())
        .await;

    for turn in 1..=2 {
        session.prompt(turn, "Work").unwrap();
        let failed = rest_of_the_turn(&mut session).await;
        assert!(
            matches!(failed.last(), Some(SessionEvent::TurnFailed { .. })),
            "unexpected end of turn {turn}: {failed:?}"
        );
    }
    session.prompt(3, "Go on").unwrap();
    let recovered = rest_of_the_turn(&mut session).await;

    assert_eq!(drafts_told_in(&recovered), [message(3, "Working again")]);
    assert_eq!(recovered.last(), Some(&ended(3, "end_turn")));
}

#[tokio::test]
async fn closed_connection_is_no_failure_of_the_provider() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(&stage.agent_playing("exit"), stage.setup())
        .await;

    session.prompt(1, "Leave").unwrap();
    let turn = rest_of_the_turn(&mut session).await;

    assert_eq!(
        turn.last(),
        Some(&SessionEvent::TurnFailed {
            turn: 1,
            failure: "the agent closed the connection".to_owned(),
            provider_failure: None,
        })
    );
}
