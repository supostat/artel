mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;
use std::future::Future;

use artel_proto::{ClientError, EventKind, ListedProject, OperatorClient};
use daemon_stage::{DaemonStage, LONGEST_WAIT, Place, git};
use sha2::{Digest, Sha256};
use task_client::{
    accept_the_changed_files, answer_about_the_files, client_with_the_project, created_task, soon,
};
use task_stage::{PROJECT, TaskStage, events_named, names_of};

const PLAN_WITH_A_GATE: &str = r#"
[[step]]
id = "plan"
instruction = "Write the plan."
gate = ["echo checked"]
base_gate = false
"#;

fn stage() -> DaemonStage {
    DaemonStage::new(env!("CARGO_BIN_EXE_arteld"))
}

async fn stage_with_a_turn_that_lasts_until_a_file() -> (TaskStage, OperatorClient) {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "turn-until-a-file");
    stage.write_workflow("feature", PLAN_WITH_A_GATE);
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;
    stage.events_with(1, "tool_call");
    (stage, client)
}

fn let_the_turn_end(stage: &TaskStage) {
    fs::write(stage.copy_directory().join("turn-may-end"), "").unwrap();
}

async fn within_the_longest_wait<Awaited>(awaited: impl Future<Output = Awaited>) -> Awaited {
    tokio::time::timeout(LONGEST_WAIT, awaited)
        .await
        .expect("the daemon did not answer in time")
}

async fn client_of(stage: &DaemonStage) -> OperatorClient {
    within_the_longest_wait(OperatorClient::connect(&stage.operator_socket()))
        .await
        .unwrap()
}

async fn register(stage: &DaemonStage, project: &str) {
    let repository = stage.repository(&format!("{project}-repository"));
    within_the_longest_wait(client_of(stage).await.add_project(project, &repository))
        .await
        .unwrap();
}

async fn listed_projects(stage: &DaemonStage) -> Result<Vec<ListedProject>, ClientError> {
    within_the_longest_wait(client_of(stage).await.list_projects()).await
}

fn revisions_of(stage: &DaemonStage, project: &str) -> Vec<String> {
    stage
        .events_of(project)
        .into_iter()
        .map(|event| {
            event
                .occurrence
                .config_revision
                .expect("an event of the daemon without config_rev")
        })
        .collect()
}

fn sha256_of_the_shared_config(stage: &DaemonStage) -> String {
    Sha256::digest(fs::read(stage.shared_config_file()).unwrap())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn shared_config_named_by_the_change_of_the_settings(change: &EventKind) -> Option<&str> {
    let EventKind::SettingsChanged {
        shared_config_sha256,
        accepted_files_sha256: Some(_),
    } = change
    else {
        panic!("a change of the settings with the accepted files was expected, got {change:?}");
    };
    shared_config_sha256.as_deref()
}

#[tokio::test]
async fn an_edit_in_the_data_directory_is_committed_and_recorded_before_the_next_operation() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    register(&stage, "demo").await;
    let revision_before_the_edit = stage.data_revision();
    let events_before_the_edit = stage.events_of("demo").len();

    stage.write_into_data_directory("workflows/default.toml", "steps = [\"implement\"]\n");
    listed_projects(&stage).await.unwrap();

    let revision_after_the_edit = stage.data_revision();
    let events = stage.events_of("demo");
    let recorded = events.last().unwrap();
    assert_ne!(revision_after_the_edit, revision_before_the_edit);
    assert_eq!(stage.uncommitted_changes_of_data(), "");
    assert_eq!(
        git(
            &stage.data_directory(),
            &["show", "--name-only", "--format=", "HEAD"]
        ),
        "workflows/default.toml"
    );
    assert_eq!(events.len(), events_before_the_edit + 1);
    assert_eq!(
        shared_config_named_by_the_change_of_the_settings(&recorded.occurrence.kind),
        None
    );
    assert_eq!(
        recorded.occurrence.config_revision.as_deref(),
        Some(revision_after_the_edit.as_str())
    );
}

#[tokio::test]
async fn every_event_of_the_daemon_carries_the_revision_the_settings_had_when_it_was_written() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage();
    let daemon = stage.start_daemon();
    let revision_at_the_start = stage.data_revision();
    register(&stage, "demo").await;
    stage.write_into_data_directory("projects/demo/config.toml", "# settings of the project\n");
    listed_projects(&stage).await.unwrap();
    let revision_after_the_edit = stage.data_revision();
    daemon.stop();
    let _restarted_daemon = stage.start_daemon();

    assert_eq!(
        names_of(&stage.events_of("demo")),
        [
            "project_registered",
            "settings_changed",
            "settings_changed",
            "daemon_stopped",
            "daemon_started",
        ]
    );
    assert_ne!(revision_after_the_edit, revision_at_the_start);
    assert_eq!(
        revisions_of(&stage, "demo"),
        [
            revision_at_the_start.clone(),
            revision_at_the_start,
            revision_after_the_edit.clone(),
            revision_after_the_edit.clone(),
            revision_after_the_edit,
        ]
    );
}

#[tokio::test]
async fn operations_between_which_nothing_changed_write_no_event_and_no_commit() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    register(&stage, "demo").await;
    let revision = stage.data_revision();
    let events = stage.events_of("demo");

    let mut client = client_of(&stage).await;
    within_the_longest_wait(client.list_projects())
        .await
        .unwrap();
    within_the_longest_wait(client.list_agents()).await.unwrap();
    listed_projects(&stage).await.unwrap();

    assert_eq!(stage.data_revision(), revision);
    assert_eq!(stage.events_of("demo"), events);
}

#[tokio::test]
async fn an_edit_left_while_the_daemon_was_down_is_committed_and_recorded_at_the_start() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage();
    let daemon = stage.start_daemon();
    register(&stage, "demo").await;
    daemon.stop();
    let revision_before_the_edit = stage.data_revision();

    stage.write_into_data_directory("workflows/default.toml", "steps = [\"implement\"]\n");
    let _restarted_daemon = stage.start_daemon();

    let revision_after_the_edit = stage.data_revision();
    let events = stage.events_of("demo");
    let [.., started, recorded] = &events[..] else {
        panic!("the start and the change are recorded: {events:#?}");
    };
    assert_ne!(revision_after_the_edit, revision_before_the_edit);
    assert_eq!(stage.uncommitted_changes_of_data(), "");
    assert_eq!(
        started.occurrence.kind,
        EventKind::DaemonStarted { keeps_ledger: true }
    );
    assert_eq!(
        shared_config_named_by_the_change_of_the_settings(&recorded.occurrence.kind),
        None
    );
    assert_eq!(
        recorded.occurrence.config_revision,
        Some(revision_after_the_edit)
    );
}

#[tokio::test]
async fn an_edit_of_the_shared_config_is_recorded_with_the_sha256_of_the_file() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    register(&stage, "demo").await;
    let revision = stage.data_revision();

    let edited_config = format!("{}\n# a note left by hand\n", stage.shared_config());
    fs::write(stage.shared_config_file(), edited_config).unwrap();
    listed_projects(&stage).await.unwrap();

    let recorded = stage.events_of("demo").pop().unwrap();
    assert_eq!(
        shared_config_named_by_the_change_of_the_settings(&recorded.occurrence.kind),
        Some(sha256_of_the_shared_config(&stage).as_str())
    );
    assert_eq!(recorded.occurrence.config_revision, Some(revision.clone()));
    assert_eq!(stage.data_revision(), revision);
}

#[tokio::test]
async fn a_project_written_into_the_shared_config_by_hand_is_served_from_the_next_operation() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    register(&stage, "demo").await;

    let edited_config = format!(
        "{}\n[projects.manual]\npath = \"/work/manual\"\n",
        stage.shared_config()
    );
    fs::write(stage.shared_config_file(), edited_config).unwrap();
    let listed = listed_projects(&stage).await.unwrap();

    let names: Vec<&str> = listed.iter().map(|project| project.name.as_str()).collect();
    assert_eq!(names, ["demo", "manual"]);
    let [change] = &stage.kinds_of("manual")[..] else {
        panic!("the journal of the new project begins with one change of the settings");
    };
    assert_eq!(
        shared_config_named_by_the_change_of_the_settings(change),
        Some(sha256_of_the_shared_config(&stage).as_str())
    );
}

#[tokio::test]
async fn a_broken_shared_config_refuses_the_operation_and_the_daemon_keeps_its_settings() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    register(&stage, "demo").await;
    let working_config = stage.shared_config();
    let events = stage.events_of("demo");

    fs::write(stage.shared_config_file(), "data_dir = [broken").unwrap();
    let refused = listed_projects(&stage).await;
    fs::write(stage.shared_config_file(), &working_config).unwrap();
    let listed = listed_projects(&stage).await.unwrap();

    let Err(ClientError::Refused { message }) = refused else {
        panic!("a refusal was expected, got {refused:?}");
    };
    assert!(message.contains("config.toml"), "{message}");
    assert_eq!(listed.len(), 1);
    assert_eq!(stage.events_of("demo"), events);
}

#[tokio::test]
async fn a_shared_config_that_moves_the_data_directory_is_refused_until_it_is_put_back() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    register(&stage, "demo").await;
    let working_config = stage.shared_config();
    let events = stage.events_of("demo");

    stage.write_shared_config_with_data_in(&stage.root().join("other-data"), "");
    let refused = listed_projects(&stage).await;
    fs::write(stage.shared_config_file(), &working_config).unwrap();
    let listed = listed_projects(&stage).await.unwrap();

    let Err(ClientError::Refused { message }) = refused else {
        panic!("a refusal was expected, got {refused:?}");
    };
    assert!(
        message.ends_with("and does not change its data directory"),
        "{message}"
    );
    assert_eq!(listed.len(), 1);
    assert_eq!(stage.events_of("demo"), events);
    assert!(!stage.root().join("other-data").exists());
}

#[tokio::test]
async fn an_edit_accepted_during_a_turn_has_force_in_the_work_that_follows_the_turn() {
    let (stage, mut client) = stage_with_a_turn_that_lasts_until_a_file().await;
    let revision_before_the_edit = stage.stage.data_revision();

    stage.write_project_config("[gate]\ntimeout = \"5m\"\n");
    accept_the_changed_files(&mut client).await;
    let_the_turn_end(&stage);
    stage.events_with(1, "gate_finished");

    let events = stage.events();
    let names = names_of(&events);
    let position_of = |name: &str| names.iter().rposition(|named| named == name).unwrap();
    let revision_after_the_edit = stage.stage.data_revision();
    assert_ne!(revision_after_the_edit, revision_before_the_edit);
    assert!(
        position_of("settings_changed") < position_of("gate_started"),
        "{names:#?}"
    );
    assert_eq!(
        events_named(&events, "gate_started")[0]
            .occurrence
            .config_revision,
        Some(revision_after_the_edit)
    );
}

#[tokio::test]
async fn a_shared_config_broken_during_a_turn_holds_the_gate_until_the_accepted_one_is_put_back() {
    let (stage, mut client) = stage_with_a_turn_that_lasts_until_a_file().await;
    let working_config = stage.stage.shared_config();

    fs::write(stage.stage.shared_config_file(), "data_dir = [broken").unwrap();
    let_the_turn_end(&stage);
    let events_before_the_answer = stage.events_with(1, "turn_ended");
    answer_about_the_files(&mut client, "revert").await.unwrap();
    let events = stage.events_with(1, "task_closed");

    assert_eq!(
        events_named(&events_before_the_answer, "gate_started").len(),
        0
    );
    assert_eq!(events_named(&events, "gate_finished").len(), 1);
    assert_eq!(stage.stage.shared_config(), working_config);
}

#[tokio::test]
async fn a_project_added_during_a_turn_is_written_over_the_accepted_text_and_accepted_at_once() {
    let (stage, mut client) = stage_with_a_turn_that_lasts_until_a_file().await;
    let config_before = stage.stage.shared_config();
    let repository = stage.stage.repository("docs-repository");

    soon(client.add_project("docs", &repository)).await.unwrap();
    let names_after_the_addition = names_of(&stage.events_of("docs"));
    let sha256_after_the_addition = sha256_of_the_shared_config(&stage.stage);
    let listed = soon(client.list_projects()).await.unwrap();

    let listed_names: Vec<&str> = listed.iter().map(|project| project.name.as_str()).collect();
    assert_eq!(listed_names, ["docs", PROJECT]);
    assert_eq!(
        names_after_the_addition,
        ["project_registered", "settings_changed"]
    );
    assert_eq!(
        shared_config_named_by_the_change_of_the_settings(
            &stage.events_of("docs").last().unwrap().occurrence.kind
        ),
        Some(sha256_after_the_addition.as_str())
    );
    assert_eq!(names_of(&stage.events_of("docs")), names_after_the_addition);
    assert!(stage.stage.shared_config().starts_with(&config_before));
    let_the_turn_end(&stage);
    stage.events_with(1, "task_closed");
}
