mod daemon_stage;
mod task_client;
mod task_stage;

use artel_proto::EventKind;
use task_client::{client_with_the_project, created_task};
use task_stage::{ScriptedAgent, TaskStage, events_named, names_of};

const STEP_WITHOUT_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

#[tokio::test]
async fn agent_that_leaves_its_described_mode_is_written_into_the_journal() {
    let stage = TaskStage::with_described_agents(
        env!("CARGO_BIN_EXE_arteld"),
        &[ScriptedAgent {
            name: "wandering",
            scenario: "leaves-its-mode",
            permission_mode: Some("default"),
        }],
        r#"implement = ["wandering"]"#,
    );
    stage.write_workflow("feature", STEP_WITHOUT_A_GATE);
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with(1, "turn_ended");

    let [changed] = events_named(&events, "permission_mode_changed")[..] else {
        panic!("the mode changed once: {:#?}", names_of(&events));
    };
    assert_eq!(
        changed.occurrence.kind,
        EventKind::PermissionModeChanged {
            from: Some("default".to_owned()),
            to: "auto".to_owned(),
        }
    );
    assert_eq!(changed.occurrence.agent.as_deref(), Some("wandering"));
    assert_eq!(changed.occurrence.step.as_deref(), Some("implement"));
    assert_eq!(changed.occurrence.turn, Some(1));
}

#[tokio::test]
async fn agent_without_a_described_mode_gives_way_to_the_one_that_has_it() {
    let stage = TaskStage::with_described_agents(
        env!("CARGO_BIN_EXE_arteld"),
        &[
            ScriptedAgent {
                name: "undescribed",
                scenario: "permission-modes",
                permission_mode: None,
            },
            ScriptedAgent {
                name: "described",
                scenario: "permission-modes",
                permission_mode: Some("default"),
            },
        ],
        r#"implement = ["undescribed", "described"]"#,
    );
    stage.write_workflow("feature", STEP_WITHOUT_A_GATE);
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with(1, "turn_ended");

    let [rejected] = events_named(&events, "agent_rejected")[..] else {
        panic!("one agent was rejected: {:#?}", names_of(&events));
    };
    let EventKind::AgentRejected { reason } = &rejected.occurrence.kind else {
        panic!("not a rejection of an agent");
    };
    assert_eq!(rejected.occurrence.agent.as_deref(), Some("undescribed"));
    assert!(
        reason.contains("name the permission mode in the field `permission_mode`"),
        "the reason does not say what to do: {reason}"
    );
    let [mode_set] = events_named(&events, "permission_mode_set")[..] else {
        panic!("the mode was set once: {:#?}", names_of(&events));
    };
    assert_eq!(
        (
            mode_set.occurrence.agent.as_deref(),
            &mode_set.occurrence.kind
        ),
        (
            Some("described"),
            &EventKind::PermissionModeSet {
                mode: "default".to_owned()
            }
        )
    );
    assert_eq!(stage.state_of("undescribed").turns_taken().unwrap(), 0);
    assert_eq!(
        stage.state_of("described").modes_set().unwrap(),
        ["default"]
    );
}
