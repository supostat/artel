#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod operator_calls;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::fs;
use std::path::PathBuf;

use daemon_stage::RunningDaemon;
use operator_calls::{let_go, write_the_programs_of_the_caller};
use task_console::{
    TASK, answer_about_the_settings, artel, arteld, assert_refused, item_about_the_settings,
    item_in, printed_by, question_about_the_unrecorded_settings,
};
use task_stage::{PROJECT, SCRIPTED_AGENT, TaskStage, wait_until};

const JOURNAL: &str = "web/journal";
const TEMPLATE: &str = "workflows/feature.toml";
const SHOWN_FILES: [&str; 2] = [".gitignore", TEMPLATE];
const INSTRUCTION_OF_THE_AGENT: &str = "\toutput\t+instruction = \"Do what the agent wants.\"\n";
const ADD_THE_PROJECT: [&str; 5] = ["project", "add", PROJECT, "web-repository", "--no-check"];
const CREATE_THE_NEXT_TASK: [&str; 5] = ["task", "create", PROJECT, "feature", "Add the pages"];

const STEP_THE_HUMAN_APPROVES: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
approve = true
"#;

const WAITS_FOR_THE_JOURNAL: &str = "project `web` starts no new work until you answer about its \
                                     journal, which arteld cannot verify: \
                                     look at it with `artel attention list`";
const WAITS_FOR_THE_SETTINGS: &str = "project `web` starts no new work until you answer about \
                                      the changed files with settings: \
                                      look at them with `artel attention list`";
const SHARED_CONFIG_WAITS: &str =
    "the shared config waits for your answer: look at it with `artel attention list`";

fn stage_with_a_task_that_waits_for_the_approval() -> TaskStage {
    let stage = TaskStage::with_one_agent(arteld(), "unrecorded-settings");
    write_the_programs_of_the_caller(&stage.stage, &stage.stage);
    stage.write_workflow("feature", STEP_THE_HUMAN_APPROVES);
    printed_by(&stage, &ADD_THE_PROJECT);
    printed_by(
        &stage,
        &["task", "create", PROJECT, "feature", "Add the cursor"],
    );
    stage.events_with_attention(1, "approval");
    stage
}

fn data_prepared_by_the_agent(stage: &TaskStage) -> PathBuf {
    stage.root().join("prepared-data")
}

fn daemon_started_on_the_data_the_agent_prepared(
    stage: &mut TaskStage,
    awaited_by_the_agent: &str,
) -> RunningDaemon {
    listed_attention(stage);
    stage.suspend_daemon();
    let_go(&stage.stage, awaited_by_the_agent);
    let mark = stage
        .copy_directory()
        .with_file_name("the-data-is-prepared");
    wait_until("the data prepared by the agent", || mark.exists());
    stage.kill_daemon_and_wait_for_its_agents();
    stage
        .stage
        .start_daemon_with_data_in(&data_prepared_by_the_agent(stage))
}

fn listed_attention(stage: &TaskStage) -> String {
    printed_by(stage, &["attention", "list"])
}

fn question_about_the_prepared_data(stage: &TaskStage, item: &str) -> String {
    question_about_the_unrecorded_settings(
        &stage.stage,
        &data_prepared_by_the_agent(stage),
        item,
        &SHOWN_FILES,
    )
}

fn put_the_template_of_the_human_in_place_of_the_prepared_one(stage: &TaskStage) {
    fs::copy(
        stage.stage.data_directory().join(TEMPLATE),
        data_prepared_by_the_agent(stage).join(TEMPLATE),
    )
    .unwrap();
}

fn task_is_done(stage: &TaskStage) -> bool {
    printed_by(stage, &["task", "show", TASK]).contains("\nstate\tdone\n")
}

#[test]
fn human_replaces_the_template_of_the_agent_and_the_task_goes_by_the_one_of_the_human() {
    let mut stage = stage_with_a_task_that_waits_for_the_approval();
    let daemon = daemon_started_on_the_data_the_agent_prepared(&mut stage, "the-project-may-stay");

    let listed = listed_attention(&stage);
    let journal_item = item_in(&listed, JOURNAL);
    let item_with_the_template_of_the_agent = item_in(&listed, "settings");
    assert!(
        listed.starts_with(&format!(
            "{JOURNAL}\titem {journal_item}\tunverified_journal\t"
        )),
        "{listed}"
    );
    assert!(
        listed.ends_with(&question_about_the_prepared_data(
            &stage,
            &item_with_the_template_of_the_agent
        )),
        "{listed}"
    );
    assert!(listed.ends_with(INSTRUCTION_OF_THE_AGENT), "{listed}");
    assert_refused(&artel(&stage, &CREATE_THE_NEXT_TASK), WAITS_FOR_THE_JOURNAL);

    put_the_template_of_the_human_in_place_of_the_prepared_one(&stage);
    let item = item_about_the_settings(&stage);
    assert_ne!(item, item_with_the_template_of_the_agent);
    let listed = listed_attention(&stage);
    assert!(
        listed.ends_with(&question_about_the_prepared_data(&stage, &item)),
        "{listed}"
    );
    let answered_about_the_template_of_the_agent = artel(
        &stage,
        &[
            "attention",
            "answer",
            "settings",
            &item_with_the_template_of_the_agent,
            "--option",
            "accept",
        ],
    );
    assert_refused(
        &answered_about_the_template_of_the_agent,
        &format!(
            "the settings: item {item_with_the_template_of_the_agent} is not open, \
             item {item} is: look at what was found with `artel attention list`"
        ),
    );

    printed_by(
        &stage,
        &[
            "attention",
            "answer",
            JOURNAL,
            &journal_item,
            "--option",
            "accept",
        ],
    );
    assert_refused(
        &artel(&stage, &CREATE_THE_NEXT_TASK),
        WAITS_FOR_THE_SETTINGS,
    );
    assert_eq!(
        answer_about_the_settings(&stage, &item, "accept"),
        format!("settings\titem {item}\tanswered\n")
    );
    assert_eq!(listed_attention(&stage), "");

    printed_by(&stage, &CREATE_THE_NEXT_TASK);
    wait_until("the approval the template of the human asks for", || {
        listed_attention(&stage).contains("\tapproval\t")
    });
    printed_by(&stage, &["review", "approve", TASK]);
    wait_until("the end of the task", || task_is_done(&stage));
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 2);
    assert_eq!(listed_attention(&stage), "");
    daemon.stop();
}

#[test]
fn project_the_agent_left_out_is_added_again_only_after_the_settings_are_accepted() {
    let mut stage = stage_with_a_task_that_waits_for_the_approval();
    let daemon = daemon_started_on_the_data_the_agent_prepared(&mut stage, "the-project-may-go");

    let listed = listed_attention(&stage);
    let item = item_in(&listed, "settings");
    assert_eq!(listed, question_about_the_prepared_data(&stage, &item));
    assert!(listed.ends_with(INSTRUCTION_OF_THE_AGENT), "{listed}");
    let config_of_the_agent = stage.stage.shared_config();
    assert!(
        !config_of_the_agent.contains("[projects"),
        "{config_of_the_agent}"
    );
    assert_refused(&artel(&stage, &ADD_THE_PROJECT), SHARED_CONFIG_WAITS);
    assert_eq!(stage.stage.shared_config(), config_of_the_agent);

    answer_about_the_settings(&stage, &item, "accept");
    printed_by(&stage, &ADD_THE_PROJECT);

    assert_eq!(
        printed_by(&stage, &["project", "list"]),
        format!("{PROJECT}\t{}\n", stage.repository().display())
    );
    assert_eq!(listed_attention(&stage), "");
    daemon.stop();
}
