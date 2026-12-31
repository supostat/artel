mod daemon_stage;
mod recorded_environments;
mod task_client;
mod task_stage;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;

use artel_proto::{
    Event, EventKind, VARIABLE_WITH_THE_NAME_OF_THE_AGENT,
    VARIABLE_WITH_THE_PATH_OF_THE_STACK_STATE,
};
use daemon_stage::{Place, write};
use recorded_environments::{
    recorded_environments, write_the_program_that_records_its_environment,
};
use task_client::{
    accept_the_changed_files, client_with_the_project, created_task, only_attention_item, soon,
};
use task_stage::{PROJECT, SCRIPTED_AGENT, TaskStage, events_named, wait_until};

const LISTED_VARIABLE: &str = "DATABASE_URL";
const VALUE_OF_THE_LISTED_VARIABLE: &str = "db of the human";
const VARIABLE_OF_THE_AGENT: &str = "ANTHROPIC_API_KEY";
const VALUE_OF_THE_VARIABLE_OF_THE_AGENT: &str = "key of the agent";
const VARIABLE_OUT_OF_THE_LIST: &str = "AWS_SECRET_ACCESS_KEY";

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

const STEP_THAT_RECORDS_ITS_ENVIRONMENT: &str = r#"
[[step]]
id = "implement"
instruction = "Make the check pass."
when = ["record-environment condition"]
gate = ["record-environment gate"]
"#;

const STEP_THAT_NEEDS_THE_LISTED_VARIABLE: &str = r#"
[[step]]
id = "implement"
instruction = "Make the check pass."
gate = ["test \"$DATABASE_URL\" = 'db of the human'"]
base_gate = false
"#;

fn long_command_that_names_the_listed_variable(stage: &TaskStage, mark: &str) -> String {
    format!(
        "touch '{}'; sleep 600 # {LISTED_VARIABLE}",
        stage.root().join(mark).display()
    )
}

fn wait_for_the_mark(stage: &TaskStage, mark: &str) {
    wait_until(&format!("the mark `{mark}`"), || {
        stage.root().join(mark).exists()
    });
}

fn write_a_step_with_the_gate(stage: &TaskStage, command: &str) {
    stage.write_workflow(
        "feature",
        &format!(
            "\n[[step]]\nid = \"implement\"\ninstruction = \"Make the check pass.\"\n\
             gate = [{command:?}]\nbase_gate = false\n"
        ),
    );
}

fn hint_about_variables_not_passed(names: &str) -> String {
    format!(
        "artel: the command or its output mentions {names}: set in arteld but not passed. \
         If the command needs such a variable, \
         name it in `env` of [safety] in config.toml of the project.\n"
    )
}

fn hint_about_variables_not_set(names: &str) -> String {
    format!(
        "artel: named in `env` of [safety] but not set in arteld: {names}. \
         arteld sees a new value only after its restart.\n"
    )
}

fn outputs_of(stage: &TaskStage, events: &[Event], kind_name: &str) -> Vec<Option<String>> {
    events_named(events, kind_name)
        .into_iter()
        .map(|event| event.body.as_ref().map(|_| stage.body_text(event)))
        .collect()
}

fn variables_of_the_daemon(stage: &TaskStage) -> Vec<(&'static str, OsString)> {
    vec![
        ("HOME", stage.stage.home_directory().into_os_string()),
        ("PATH", stage.stage.path_with_the_programs()),
        ("LANG", OsString::from("C")),
        (
            LISTED_VARIABLE,
            OsString::from(VALUE_OF_THE_LISTED_VARIABLE),
        ),
        (
            VARIABLE_OF_THE_AGENT,
            OsString::from(VALUE_OF_THE_VARIABLE_OF_THE_AGENT),
        ),
        (VARIABLE_OUT_OF_THE_LIST, OsString::from("key of the human")),
    ]
}

fn stage_with(scenario: &str) -> TaskStage {
    let mut stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    write_the_program_that_records_its_environment(&stage);
    stage.start_the_agent_by_shell(&format!(
        "record-environment agent; exec {}",
        stage.shell_command_playing(scenario)
    ));
    write(
        &stage.stage.shared_config_file(),
        &stage
            .stage
            .shared_config()
            .replace("\"PATH\"", &format!("{VARIABLE_OF_THE_AGENT:?}")),
    );
    stage.stop_daemon();
    let variables = variables_of_the_daemon(&stage);
    stage.start_daemon_again_with_only(&variables);
    stage
}

fn listed_environment(stage: &TaskStage) -> BTreeMap<String, String> {
    variables_of_the_daemon(stage)
        .into_iter()
        .filter(|(name, _)| ![VARIABLE_OF_THE_AGENT, VARIABLE_OUT_OF_THE_LIST].contains(name))
        .map(|(name, value)| (name.to_owned(), value.into_string().unwrap()))
        .collect()
}

fn environments_of_commands(stage: &TaskStage) -> Vec<(String, BTreeMap<String, String>)> {
    let mut environments = recorded_environments(stage);
    environments.retain(|(recorded_by, _)| recorded_by != "agent");
    environments
}

fn environments_of_agents(stage: &TaskStage) -> Vec<BTreeMap<String, String>> {
    recorded_environments(stage)
        .into_iter()
        .filter(|(recorded_by, _)| recorded_by == "agent")
        .map(|(_, mut variables)| {
            variables.retain(|name, _| !name.starts_with("GIT_CONFIG_"));
            variables
        })
        .collect()
}

fn environment_of_the_agent(
    listed: impl IntoIterator<Item = (String, String)>,
) -> BTreeMap<String, String> {
    let given_to_the_agent_alone = [
        (VARIABLE_OF_THE_AGENT, VALUE_OF_THE_VARIABLE_OF_THE_AGENT),
        (VARIABLE_WITH_THE_NAME_OF_THE_AGENT, SCRIPTED_AGENT),
    ];
    listed
        .into_iter()
        .chain(given_to_the_agent_alone.map(|(name, value)| (name.to_owned(), value.to_owned())))
        .collect()
}

fn assert_only_the_listed_variables_were_passed(stage: &TaskStage) {
    for (command, environment) in environments_of_commands(stage) {
        assert_eq!(environment, listed_environment(stage), "{command}");
    }
}

fn recording_commands(stage: &TaskStage) -> Vec<String> {
    environments_of_commands(stage)
        .into_iter()
        .map(|(command, _)| command)
        .collect()
}

#[tokio::test]
async fn every_command_of_a_task_gets_the_listed_environment_and_nothing_else() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage_with("three_turns");
    stage.write_project_config(EVERY_COMMAND_RECORDS_ITS_ENVIRONMENT);
    stage.write_workflow("feature", STEP_THAT_RECORDS_ITS_ENVIRONMENT);
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with(2, "copy_script_finished");

    assert_eq!(
        recording_commands(&stage),
        [
            "condition",
            "count",
            "count",
            "gate",
            "gate",
            "quick",
            "setup",
            "teardown"
        ]
    );
    assert_only_the_listed_variables_were_passed(&stage);
    assert_eq!(
        environments_of_agents(&stage),
        [environment_of_the_agent(listed_environment(&stage))]
    );
}

#[tokio::test]
async fn command_that_saves_the_stack_gets_the_listed_environment_and_the_place_of_the_state() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage_with("three_turns");
    stage.write_project_config(&EVERY_COMMAND_RECORDS_ITS_ENVIRONMENT.replace(
        "[worktree]\n",
        "[worktree]\nsnapshot = [\"record-environment snapshot\"]\n\
             restore = [\"record-environment restore\"]\n",
    ));
    stage.write_workflow("feature", STEP_THAT_RECORDS_ITS_ENVIRONMENT);
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(2, "copy_script_finished");

    let (of_the_snapshots, of_other_commands): (Vec<_>, Vec<_>) = environments_of_commands(&stage)
        .into_iter()
        .partition(|(command, _)| command == "snapshot");
    let entry_into_the_step = events_named(&events, "step_entered")[0].sequence_number;
    let place_of_the_state = stage
        .stage
        .data_directory()
        .join(format!("projects/{PROJECT}/worktrees/.stack/{}", task.task))
        .join(format!("{PROJECT}-{}-{entry_into_the_step}", task.task));
    let mut environment_of_the_snapshot = listed_environment(&stage);
    environment_of_the_snapshot.insert(
        VARIABLE_WITH_THE_PATH_OF_THE_STACK_STATE.to_owned(),
        place_of_the_state.display().to_string(),
    );
    assert_eq!(
        of_the_snapshots,
        [("snapshot".to_owned(), environment_of_the_snapshot)]
    );
    assert_eq!(of_other_commands.len(), 8);
    for (command, environment) in of_other_commands {
        assert_eq!(environment, listed_environment(&stage), "{command}");
    }
    assert_eq!(
        environments_of_agents(&stage),
        [environment_of_the_agent(listed_environment(&stage))]
    );
}

#[tokio::test]
async fn every_command_of_a_readiness_check_gets_the_listed_environment_and_nothing_else() {
    let _place = Place::of_a_test_that_leaves_no_process();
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
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage_with("three_turns");
    stage.write_workflow("feature", STEP_THAT_NEEDS_THE_LISTED_VARIABLE);

    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with_attention(2, "no_ready_signal");
    stage.write_project_config("[safety]\nenv = [\"DATABASE_URL\"]\n");
    accept_the_changed_files(&mut client).await;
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
    let hint = hint_about_variables_not_passed(LISTED_VARIABLE);
    assert_eq!(
        outputs_of(&stage, &events, "gate_command_finished"),
        [Some(hint.clone()), None]
    );
    let message_about_the_red_gate = stage.prompt_of_turn(SCRIPTED_AGENT, 2);
    assert!(
        message_about_the_red_gate.contains("Gate attempt 1 failed")
            && message_about_the_red_gate.contains(hint.trim_end()),
        "{message_about_the_red_gate}"
    );
}

#[tokio::test]
async fn failed_setup_and_teardown_name_only_the_variables_of_their_failed_command() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage_with("single_turn");
    stage.write_workflow("feature", STEP_THAT_RECORDS_ITS_ENVIRONMENT);
    stage.write_project_config(
        "[safety]\nenv = [\"CACHE_URL\"]\n\n[worktree]\n\
         setup = [\"echo AWS_SECRET_ACCESS_KEY\", \"echo no DATABASE_URL; exit 4\"]\n\
         teardown = [\"echo gone; exit 5\"]\n",
    );
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "copy_setup_failed");
    let failure = only_attention_item(&mut client).await;
    soon(client.abandon_task(&task)).await.unwrap();
    let events = stage.events_with(2, "copy_script_finished");

    let output_of_the_setup = format!(
        "$ echo AWS_SECRET_ACCESS_KEY\nAWS_SECRET_ACCESS_KEY\n\
         $ echo no DATABASE_URL; exit 4\nno DATABASE_URL\n{}{}",
        hint_about_variables_not_passed(LISTED_VARIABLE),
        hint_about_variables_not_set("CACHE_URL")
    );
    assert_eq!(failure.output.as_ref(), Some(&output_of_the_setup));
    assert_eq!(
        outputs_of(&stage, &events, "copy_script_finished"),
        [
            Some(output_of_the_setup),
            Some(format!(
                "$ echo gone; exit 5\ngone\n{}",
                hint_about_variables_not_set("CACHE_URL")
            )),
        ]
    );
}

#[tokio::test]
async fn command_and_setup_stopped_by_the_human_get_no_hint() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage_with("three_turns");
    let gate = long_command_that_names_the_listed_variable(&stage, "gate-runs");
    write_a_step_with_the_gate(&stage, &gate);
    let mut client = client_with_the_project(&stage).await;

    let task_with_a_gate = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task_with_a_gate)).await.unwrap();
    wait_for_the_mark(&stage, "gate-runs");
    soon(client.abandon_task(&task_with_a_gate)).await.unwrap();
    let events_of_the_gate = stage.events_with(1, "gate_command_finished");
    let scripts_before = events_named(
        &stage.events_with(2, "copy_script_finished"),
        "copy_script_finished",
    )
    .len();
    let setup = long_command_that_names_the_listed_variable(&stage, "setup-runs");
    stage.write_project_config(&format!("[worktree]\nsetup = [{setup:?}]\n"));
    let task_with_a_setup = created_task(&mut client, "feature").await;
    wait_for_the_mark(&stage, "setup-runs");
    soon(client.abandon_task(&task_with_a_setup)).await.unwrap();
    let events_of_the_setup = stage.events_with(scripts_before + 2, "copy_script_finished");

    assert_eq!(
        outputs_of(&stage, &events_of_the_gate, "gate_command_finished"),
        [None]
    );
    assert_eq!(
        outputs_of(&stage, &events_of_the_setup, "copy_script_finished")[scripts_before],
        Some(format!("$ {setup}\n"))
    );
}

#[tokio::test]
async fn command_stopped_at_its_time_limit_gets_the_hint() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage_with("three_turns");
    let gate = long_command_that_names_the_listed_variable(&stage, "gate-runs");
    write_a_step_with_the_gate(&stage, &gate);
    stage.write_project_config("[gate]\ntimeout = \"1s\"\n");
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "gate_command_finished");

    assert_eq!(
        outputs_of(&stage, &events, "gate_command_finished"),
        [Some(hint_about_variables_not_passed(LISTED_VARIABLE))]
    );
}

#[tokio::test]
async fn hint_ends_the_output_in_a_readiness_report_and_changes_no_failed_test() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage_with("hold");
    let prints_a_failed_test = "printf 'failures:\\n    adds\\n\\n\
         test result: FAILED. 0 passed; 1 failed;\\nno DATABASE_URL'; exit 1";
    let prints_no_test = "echo no DATABASE_URL; exit 1";
    stage.stage.write_into_data_directory(
        &format!("projects/{PROJECT}/workflows/checked.toml"),
        &format!(
            "name = \"checked\"\n\n[[step]]\nid = \"implement\"\ninstruction = \"Implement.\"\n\
             gate = {:?}\n",
            [prints_a_failed_test, prints_no_test]
        ),
    );
    let mut client = client_with_the_project(&stage).await;

    soon(client.check_project(PROJECT)).await.unwrap();
    wait_until("the end of the readiness check", || {
        !events_named(&stage.events(), "readiness_finished").is_empty()
    });
    let report = soon(client.project_readiness(PROJECT)).await.unwrap();

    let hint = hint_about_variables_not_passed(LISTED_VARIABLE);
    let [with_a_failed_test, without_tests] = &report.runs.repeatability.red_commands[..] else {
        panic!("{:#?}", report.runs.repeatability);
    };
    assert_eq!(
        with_a_failed_test
            .failed_tests
            .iter()
            .map(|test| test.name.as_str())
            .collect::<Vec<_>>(),
        ["adds"]
    );
    for tail in &without_tests.output_tails {
        assert_eq!(tail.text, format!("no DATABASE_URL\n{}", hint.trim_end()));
    }
    assert_eq!(without_tests.output_tails.len(), 2);
    let outputs = outputs_of(&stage, &stage.events(), "check_command_finished");
    assert_eq!(outputs.len(), 4);
    for output in outputs {
        let output = output.unwrap();
        assert!(
            output.ends_with(&format!("no DATABASE_URL\n{hint}")),
            "{output}"
        );
    }
}

#[tokio::test]
async fn variable_listed_between_two_tasks_reaches_the_agent_of_the_second_one() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage_with("three_turns");
    stage.write_workflow("feature", STEP_THAT_RECORDS_ITS_ENVIRONMENT);
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    let agents_before = environments_of_agents(&stage);
    stage.write_project_config("[safety]\nenv = [\"DATABASE_URL\"]\n");
    accept_the_changed_files(&mut client).await;
    created_task(&mut client, "feature").await;
    stage.events_with_attention(2, "no_ready_signal");
    let agents_after = environments_of_agents(&stage);

    let with_the_variable = environment_of_the_agent(listed_environment(&stage));
    let mut without_the_variable = with_the_variable.clone();
    without_the_variable.remove(LISTED_VARIABLE);
    assert_eq!(agents_before, [without_the_variable.clone()]);
    assert_eq!(
        BTreeSet::from_iter(agents_after),
        BTreeSet::from([without_the_variable, with_the_variable])
    );
}
