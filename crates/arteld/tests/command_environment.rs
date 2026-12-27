mod daemon_stage;
mod task_client;
mod task_stage;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;

use artel_proto::EventKind;
use task_client::{client_with_the_project, created_task, soon};
use task_stage::{PROJECT, SCRIPTED_AGENT, TaskStage, events_named, wait_until};

const LISTED_VARIABLE: &str = "DATABASE_URL";
const VALUE_OF_THE_LISTED_VARIABLE: &str = "db of the human";
const VARIABLE_OUT_OF_THE_LIST: &str = "AWS_SECRET_ACCESS_KEY";
const VARIABLES_OF_THE_SHELL_ITSELF: [&str; 4] = ["PWD", "OLDPWD", "SHLVL", "_"];

const EVERY_COMMAND_RECORDS_ITS_ENVIRONMENT: &str = r#"
[safety]
env = ["DATABASE_URL"]

[worktree]
setup = ["record-environment setup"]
teardown = ["record-environment teardown"]

[gate]
quick = ["record-environment quick"]
count = "record-environment count; echo 1"
"#;

const STEP_WITH_A_RECORDING_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Make the check pass."
gate = ["record-environment gate"]
"#;

const STEP_THAT_NEEDS_THE_LISTED_VARIABLE: &str = r#"
[[step]]
id = "implement"
instruction = "Make the check pass."
gate = ["test \"$DATABASE_URL\" = 'db of the human'"]
base_gate = false
"#;

fn variables_of_the_daemon(stage: &TaskStage) -> Vec<(&'static str, OsString)> {
    vec![
        ("HOME", stage.stage.home_directory().into_os_string()),
        ("PATH", stage.stage.path_with_the_programs()),
        ("LANG", OsString::from("C")),
        (
            LISTED_VARIABLE,
            OsString::from(VALUE_OF_THE_LISTED_VARIABLE),
        ),
        (VARIABLE_OUT_OF_THE_LIST, OsString::from("key of the human")),
    ]
}

fn stage_with(scenario: &str) -> TaskStage {
    let mut stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.stage.write_program(
        "record-environment",
        &format!(
            "env > \"$(mktemp '{}/environments-'\"$1\"'.XXXXXX')\"",
            stage.root().display()
        ),
    );
    stage.stop_daemon();
    let variables = variables_of_the_daemon(&stage);
    stage.start_daemon_again_with_only(&variables);
    stage
}

fn listed_environment(stage: &TaskStage) -> BTreeMap<String, String> {
    variables_of_the_daemon(stage)
        .into_iter()
        .filter(|(name, _)| *name != VARIABLE_OUT_OF_THE_LIST)
        .map(|(name, value)| (name.to_owned(), value.into_string().unwrap()))
        .collect()
}

fn recorded_environments(stage: &TaskStage) -> Vec<(String, BTreeMap<String, String>)> {
    let mut environments: Vec<(String, BTreeMap<String, String>)> = fs::read_dir(stage.root())
        .unwrap()
        .filter_map(|entry| {
            let entry = entry.unwrap();
            let file_name = entry.file_name().into_string().unwrap();
            let (command, _) = file_name.strip_prefix("environments-")?.split_once('.')?;
            let variables = fs::read_to_string(entry.path())
                .unwrap()
                .lines()
                .map(|line| line.split_once('=').unwrap())
                .filter(|(name, _)| !VARIABLES_OF_THE_SHELL_ITSELF.contains(name))
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .collect();
            Some((command.to_owned(), variables))
        })
        .collect();
    environments.sort();
    environments
}

fn assert_only_the_listed_variables_were_passed(stage: &TaskStage) {
    for (command, environment) in recorded_environments(stage) {
        assert_eq!(environment, listed_environment(stage), "{command}");
    }
}

fn recording_commands(stage: &TaskStage) -> Vec<String> {
    recorded_environments(stage)
        .into_iter()
        .map(|(command, _)| command)
        .collect()
}

#[tokio::test]
async fn every_command_of_a_task_gets_the_listed_environment_and_nothing_else() {
    let stage = stage_with("three_turns");
    stage.write_project_config(EVERY_COMMAND_RECORDS_ITS_ENVIRONMENT);
    stage.write_workflow("feature", STEP_WITH_A_RECORDING_GATE);
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with(2, "copy_script_finished");

    assert_eq!(
        recording_commands(&stage),
        [
            "count", "count", "gate", "gate", "quick", "setup", "teardown"
        ]
    );
    assert_only_the_listed_variables_were_passed(&stage);
}

#[tokio::test]
async fn every_command_of_a_readiness_check_gets_the_listed_environment_and_nothing_else() {
    let stage = stage_with("hold");
    stage
        .stage
        .write_program("cargo", "record-environment \"cargo-$1\"");
    stage.commit_into_repository(
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    );
    stage.write_project_config(
        &EVERY_COMMAND_RECORDS_ITS_ENVIRONMENT
            .replace("quick = [\"record-environment quick\"]\n", ""),
    );
    let mut client = client_with_the_project(&stage).await;

    soon(client.check_project(PROJECT)).await.unwrap();
    wait_until("the end of the readiness check", || {
        !events_named(&stage.events(), "readiness_finished").is_empty()
    });

    assert_eq!(
        BTreeSet::from_iter(recording_commands(&stage)),
        BTreeSet::from(
            [
                "setup",
                "cargo-build",
                "cargo-test",
                "cargo-clippy",
                "cargo-fmt",
                "count",
                "teardown",
            ]
            .map(str::to_owned)
        )
    );
    assert_only_the_listed_variables_were_passed(&stage);
}

#[tokio::test]
async fn variable_listed_after_a_red_gate_reaches_the_next_one() {
    let stage = stage_with("three_turns");
    stage.write_workflow("feature", STEP_THAT_NEEDS_THE_LISTED_VARIABLE);

    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with_attention(2, "no_ready_signal");
    stage.write_project_config("[safety]\nenv = [\"DATABASE_URL\"]\n");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "step_passed");

    let results_of_the_gate: Vec<&EventKind> = events_named(&events, "gate_finished")
        .into_iter()
        .map(|event| &event.occurrence.kind)
        .collect();
    assert_eq!(
        results_of_the_gate,
        [
            &EventKind::GateFinished { passed: false },
            &EventKind::GateFinished { passed: true }
        ]
    );
    assert!(
        stage
            .prompt_of_turn(SCRIPTED_AGENT, 2)
            .contains("Gate attempt 1 failed")
    );
}
