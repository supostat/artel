mod agent_stage;

use agent_stage::{AgentStage, SCRIPTED_AGENT, drafts_told_in, message, rest_of_the_turn};
use artel_agents::{AcpSession, SessionError, SessionSetup};
use artel_proto::EventKind;

fn setup_in_mode(stage: &AgentStage, permission_mode: Option<&str>) -> SessionSetup {
    SessionSetup {
        permission_mode: permission_mode.map(str::to_owned),
        ..stage.setup()
    }
}

fn opening_events_after_the_capabilities(session: &AcpSession) -> Vec<EventKind> {
    session
        .opening_drafts()
        .iter()
        .skip(2)
        .map(|draft| draft.occurrence.kind.clone())
        .collect()
}

async fn refusal_to_open(scenario: &str, permission_mode: Option<&str>) -> (String, Vec<String>) {
    let stage = AgentStage::new();
    let opened = stage
        .try_to_open(
            &stage.agent_playing(scenario),
            setup_in_mode(&stage, permission_mode),
        )
        .await;
    let modes_set = stage.state_of(SCRIPTED_AGENT).modes_set().unwrap();
    match opened {
        Err(SessionError::NotOpened {
            stage: "session/set_mode",
            failure,
            ..
        }) => (failure, modes_set),
        Err(another) => panic!("the session was refused for another reason: {another}"),
        Ok(session) => panic!("session {} was opened", session.id()),
    }
}

#[tokio::test]
async fn a_new_session_works_in_the_described_mode() {
    let stage = AgentStage::new();

    let session = stage
        .open(
            &stage.agent_playing("permission-modes"),
            setup_in_mode(&stage, Some("default")),
        )
        .await;

    assert_eq!(
        stage.state_of(SCRIPTED_AGENT).modes_set().unwrap(),
        ["default"]
    );
    assert_eq!(session.capabilities().modes, ["auto", "default", "plan"]);
    assert_eq!(
        opening_events_after_the_capabilities(&session),
        [EventKind::PermissionModeSet {
            mode: "default".to_owned()
        }]
    );
}

#[tokio::test]
async fn a_loaded_session_gets_the_described_mode_again() {
    let stage = AgentStage::new();
    let agent = stage.agent_playing("permission-modes");
    let mut first_process = stage
        .open(&agent, setup_in_mode(&stage, Some("default")))
        .await;
    first_process.prompt(1, "Begin").unwrap();
    rest_of_the_turn(&mut first_process).await;
    let session = first_process.id().to_owned();
    drop(first_process);

    let second_process = stage
        .open(
            &agent,
            SessionSetup {
                previous_session: Some(session.clone()),
                ..setup_in_mode(&stage, Some("default"))
            },
        )
        .await;

    assert_eq!(
        stage.state_of(SCRIPTED_AGENT).modes_set().unwrap(),
        ["default", "default"]
    );
    assert_eq!(
        opening_events_after_the_capabilities(&second_process),
        [
            EventKind::PermissionModeSet {
                mode: "default".to_owned()
            },
            EventKind::SessionLoaded { session }
        ]
    );
}

#[tokio::test]
async fn an_agent_that_leaves_the_described_mode_is_noticed_once() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(
            &stage.agent_playing("leaves-its-mode"),
            setup_in_mode(&stage, Some("default")),
        )
        .await;

    session.prompt(1, "Begin").unwrap();
    let turn = rest_of_the_turn(&mut session).await;

    assert_eq!(
        drafts_told_in(&turn),
        [
            message(1, "Still asking, going on alone"),
            (
                Some(1),
                EventKind::PermissionModeChanged {
                    from: Some("default".to_owned()),
                    to: "auto".to_owned(),
                },
                None
            ),
            message(1, "Done alone"),
        ]
    );
}

#[tokio::test]
async fn a_mode_announced_before_the_described_one_was_set_is_no_change() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(
            &stage.agent_playing("permission-modes"),
            setup_in_mode(&stage, Some("default")),
        )
        .await;

    session.prompt(1, "Begin").unwrap();
    let turn = rest_of_the_turn(&mut session).await;

    assert_eq!(drafts_told_in(&turn), [message(1, "First turn")]);
}

#[tokio::test]
async fn an_agent_with_modes_is_refused_until_its_description_names_one() {
    let (failure, modes_set) = refusal_to_open("permission-modes", None).await;

    assert_eq!(
        failure,
        "the agent would work in its mode `auto`: name the permission mode in the field \
         `permission_mode` of its description, one of `auto`, `default`, `plan`"
    );
    assert_eq!(modes_set, Vec::<String>::new());
}

#[tokio::test]
async fn a_mode_the_agent_does_not_declare_is_refused() {
    let (failure, modes_set) = refusal_to_open("permission-modes", Some("ask")).await;

    assert_eq!(
        failure,
        "the agent declares no permission mode `ask`, it declares `auto`, `default`, `plan`"
    );
    assert_eq!(modes_set, Vec::<String>::new());
}

#[tokio::test]
async fn a_mode_described_for_an_agent_without_modes_is_refused() {
    let (failure, _) = refusal_to_open("single_turn", Some("default")).await;

    assert_eq!(
        failure,
        "the description of the agent names the permission mode `default`, but the agent \
         declares no modes"
    );
}

#[tokio::test]
async fn a_mode_the_agent_refuses_to_take_leaves_the_session_unopened() {
    let (failure, modes_set) = refusal_to_open("permission-modes", Some("plan")).await;

    assert!(
        failure.contains("mode plan is not available"),
        "the refusal of the agent is lost: {failure}"
    );
    assert_eq!(modes_set, Vec::<String>::new());
}
