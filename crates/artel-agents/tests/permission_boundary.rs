mod agent_stage;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use agent_stage::{
    AgentStage, Told, drafts_told_in, ended, message, next_event, rest_of_the_turn, write,
};
use artel_agents::{AcpSession, PermissionBoundary, SessionEvent, SessionSetup};
use artel_core::attention::PermissionRequest;
use artel_proto::{EventKind, PermissionOption};

fn option(id: &str, name: &str, kind: &str) -> PermissionOption {
    PermissionOption {
        id: id.to_owned(),
        name: name.to_owned(),
        kind: kind.to_owned(),
    }
}

fn decided_once(turn: u64, request: &str, description: String) -> Told {
    (
        Some(turn),
        EventKind::PermissionDecided {
            request: request.to_owned(),
            option: "once".to_owned(),
        },
        Some(description),
    )
}

async fn described_request(session: &mut AcpSession, awaited: &str) -> String {
    let asked = next_event(session).await;
    let SessionEvent::PermissionRequested { request, .. } = asked else {
        panic!("not a request of a permission: {asked:?}");
    };
    session.decide_permission(awaited, "allow").unwrap();
    rest_of_the_turn(session).await;
    request.description
}

fn directory_linked_into_the_copy(stage: &AgentStage) -> PathBuf {
    let directory_outside_the_copy = stage.root().join("shared-cache");
    write(
        &directory_outside_the_copy.join("package/index.txt"),
        "cached package\n",
    );
    symlink(
        &directory_outside_the_copy,
        stage.copy().join("vendor-cache"),
    )
    .unwrap();
    directory_outside_the_copy
}

#[tokio::test]
async fn paths_inside_the_copy_are_allowed_once_without_the_human() {
    let stage = AgentStage::new();
    let copy = stage.copy();
    fs::create_dir_all(copy.join("drafts")).unwrap();
    let mut session = stage
        .open(&stage.agent_playing("permission_inside"), stage.setup())
        .await;

    session.prompt(1, "Edit the notes").unwrap();
    let turn = rest_of_the_turn(&mut session).await;

    let description = format!(
        "Edit notes: {0}/notes.txt, {0}/drafts/new/outline.txt, {0}/drafts/../notes.txt",
        copy.display()
    );
    assert_eq!(
        drafts_told_in(&turn),
        vec![
            decided_once(1, "edit-1", description),
            message(1, "permission edit-1: once"),
        ]
    );
    assert_eq!(turn.last(), Some(&ended(1, "end_turn")));
}

#[tokio::test]
async fn a_path_outside_the_copy_goes_to_the_human_with_the_options_of_the_agent() {
    let stage = AgentStage::new();
    let copy = stage.copy();
    let mut session = stage
        .open(&stage.agent_playing("permission"), stage.setup())
        .await;

    session.prompt(1, "Edit the notes").unwrap();
    let asked = next_event(&mut session).await;
    session.decide_permission("edit-1", "reject").unwrap();
    let after_the_decision = rest_of_the_turn(&mut session).await;

    assert_eq!(
        asked,
        SessionEvent::PermissionRequested {
            turn: 1,
            request: PermissionRequest {
                request: "edit-1".to_owned(),
                description: format!(
                    "Edit notes.txt: {0}/notes.txt, {0}/../outside.txt",
                    copy.display()
                ),
                options: vec![
                    option("allow", "Allow once", "allow_once"),
                    option("reject", "Reject", "reject_once"),
                ],
            },
        }
    );
    assert_eq!(
        drafts_told_in(&after_the_decision),
        vec![message(1, "permission edit-1: rejectAfter the permission")]
    );
    assert_eq!(after_the_decision.last(), Some(&ended(1, "end_turn")));
}

#[tokio::test]
async fn a_path_that_ends_the_title_is_not_named_again() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(
            &stage.agent_playing("permission_titled_with_path"),
            stage.setup(),
        )
        .await;

    session.prompt(1, "Write the notes").unwrap();
    let titled_with_the_path = described_request(&mut session, "write-1").await;
    session.prompt(2, "Write them again").unwrap();
    let titled_with_a_longer_path = described_request(&mut session, "write-2").await;

    assert_eq!(titled_with_the_path, "Write /outside-of-the-copy/notes.txt");
    assert_eq!(
        titled_with_a_longer_path,
        "Write /outside-of-the-copy/notes.txt.bak: /outside-of-the-copy/notes.txt"
    );
}

#[tokio::test]
async fn a_link_that_leads_outside_the_copy_goes_to_the_human() {
    let stage = AgentStage::new();
    directory_linked_into_the_copy(&stage);
    let mut session = stage
        .open(
            &stage.agent_playing("permission_through_link"),
            stage.setup(),
        )
        .await;

    session.prompt(1, "Edit the cached package").unwrap();
    let asked = next_event(&mut session).await;

    assert!(
        matches!(&asked, SessionEvent::PermissionRequested { turn: 1, request } if request.request == "edit-1"),
        "unexpected event: {asked:?}"
    );
}

#[tokio::test]
async fn a_link_to_a_shared_directory_stays_inside_the_boundary() {
    let stage = AgentStage::new();
    let shared_directory = directory_linked_into_the_copy(&stage);
    let mut session = stage
        .open(
            &stage.agent_playing("permission_through_link"),
            SessionSetup {
                boundary: PermissionBoundary::around(&stage.copy(), &[shared_directory]).unwrap(),
                ..stage.setup()
            },
        )
        .await;

    session.prompt(1, "Edit the cached package").unwrap();
    let turn = rest_of_the_turn(&mut session).await;

    let description = format!(
        "Edit the cached package: {}/vendor-cache/package/index.txt",
        stage.copy().display()
    );
    assert_eq!(
        drafts_told_in(&turn),
        vec![
            decided_once(1, "edit-1", description),
            message(1, "permission edit-1: once"),
        ]
    );
}

#[tokio::test]
async fn a_request_without_an_allow_once_option_goes_to_the_human() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(
            &stage.agent_playing("permission_without_allow_once"),
            stage.setup(),
        )
        .await;

    session.prompt(1, "Edit the notes").unwrap();
    let asked = next_event(&mut session).await;

    assert_eq!(
        asked,
        SessionEvent::PermissionRequested {
            turn: 1,
            request: PermissionRequest {
                request: "edit-1".to_owned(),
                description: format!("Edit notes.txt: {}/notes.txt", stage.copy().display()),
                options: vec![
                    option("always", "Allow always", "allow_always"),
                    option("reject", "Reject", "reject_once"),
                ],
            },
        }
    );
}

#[tokio::test]
async fn a_request_that_names_no_path_is_not_caught_by_the_boundary() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(
            &stage.agent_playing("permission_without_paths"),
            stage.setup(),
        )
        .await;

    session.prompt(1, "Run the tests").unwrap();
    let turn = rest_of_the_turn(&mut session).await;

    assert_eq!(
        drafts_told_in(&turn),
        vec![
            decided_once(1, "shell-1", "Run cargo test".to_owned()),
            message(1, "permission shell-1: once"),
        ]
    );
}
