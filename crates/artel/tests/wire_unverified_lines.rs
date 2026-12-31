#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod operator_calls;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use daemon_stage::Place;
use operator_calls::{let_go, write_the_programs_of_the_caller};
use task_console::{
    TASK, answer_about_the_settings, artel, arteld, item_in, number_of_the_last_attention,
    printed_by,
};
use task_stage::{PROJECT, SCRIPTED_AGENT, TaskStage, events_named, names_of, wait_until};

const LONG_ENOUGH_FOR_WORK_TO_START: Duration = Duration::from_secs(1);
const JOURNAL: &str = "web/journal";
const ACCEPTED_CONFIG: &str = "[gate]\ntimeout = \"5m\"\n";
const CONFIG_OF_THE_AGENT: &str = "[gate]\ntimeout = \"5m\"\n[safety]\nenv = [\"CURSOR_URL\"]\n";

const STEP_THE_HUMAN_APPROVES: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
approve = true
"#;

const WAITS_FOR_THE_ANSWER: &str = "waits\tno new work starts and the task does not close until \
                                    you answer about the journal of the project, which arteld \
                                    cannot verify: look at it with `artel attention list`\n";

fn stage_with_the_project() -> TaskStage {
    let stage = TaskStage::with_one_agent(arteld(), "unverified-lines");
    write_the_programs_of_the_caller(&stage.stage, &stage.stage);
    stage.write_project_config(ACCEPTED_CONFIG);
    stage.write_workflow("feature", STEP_THE_HUMAN_APPROVES);
    printed_by(
        &stage,
        &["project", "add", PROJECT, "web-repository", "--no-check"],
    );
    stage
}

fn config_of_the_project(stage: &TaskStage) -> String {
    let config = stage
        .stage
        .data_directory()
        .join("projects/web/config.toml");
    fs::read_to_string(config).unwrap()
}

fn lines_of_the_journal(stage: &TaskStage) -> Vec<String> {
    let journal = stage.stage.data_directory().join("projects/web/journal");
    let mut day_files: Vec<PathBuf> = fs::read_dir(journal)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|file| file.extension().is_some_and(|found| found == "jsonl"))
        .collect();
    day_files.sort();
    day_files
        .iter()
        .flat_map(|day_file| {
            let written = fs::read_to_string(day_file).unwrap();
            written.lines().map(str::to_owned).collect::<Vec<_>>()
        })
        .collect()
}

fn let_the_agent_hide_its_edit_before_arteld_is_killed(stage: &mut TaskStage) {
    printed_by(stage, &["attention", "list"]);
    stage.suspend_daemon();
    let_go(&stage.stage, "the-approval-is-asked");
    let mark = stage.copy_directory().with_file_name("the-edit-is-hidden");
    wait_until("the forgery of the agent", || mark.exists());
    stage.kill_daemon_and_wait_for_its_agents();
}

fn questions_about_the_forgery(
    stage: &TaskStage,
    journal_item: &str,
    settings_item: &str,
) -> String {
    let names = names_of(&stage.events());
    let lines = lines_of_the_journal(stage);
    let taken_without_a_check = names
        .iter()
        .position(|name| name == "unverified_journal_found")
        .unwrap();
    let shown: Vec<&String> = names[..taken_without_a_check]
        .iter()
        .zip(&lines)
        .filter(|(name, _)| ["settings_changed", "daemon_stopped"].contains(&name.as_str()))
        .map(|(_, line)| line)
        .collect();
    assert_eq!(
        names[taken_without_a_check - 2..taken_without_a_check],
        ["daemon_started", "daemon_stopped"]
    );
    let shown_lines: String = shown
        .iter()
        .map(|line| format!("\toutput\t  {line}\n"))
        .collect();
    format!(
        "{JOURNAL}\titem {journal_item}\tunverified_journal\t\
         arteld cannot verify the journal of project `web` in the data directory {}: \
         arteld has no record of where this journal ended. \
         New work and the closing of tasks wait for your answer. \
         Do you accept the journal as it is now?\n\
         \toption accept\tAccept the journal\n\
         \toutput\tevent {journal_item}: arteld has no record of where this journal ended, \
         lines taken without a check: {taken_without_a_check}\n\
         \toutput\tlines about approvals, closed tasks, stops of arteld and settings: {}\n\
         {shown_lines}\
         settings\titem {settings_item}\tunaccepted_files\t\
         Files with settings changed while processes of artel worked: \
         somebody the unverified journal of project `web` may hide. \
         The changes have no force until you answer. Project `web` waits for the answer. \
         Do you accept the changes?\n\
         \toption accept\tAccept the changes\n\
         \toption revert\tPut the accepted files back\n\
         \toutput\tchanged projects/web/config.toml\n\
         \toutput\tprojects/web/config.toml\n\
         \toutput\t@@ -1,2 +1,4 @@\n\
         \toutput\t [gate]\n\
         \toutput\t timeout = \"5m\"\n\
         \toutput\t+[safety]\n\
         \toutput\t+env = [\"CURSOR_URL\"]\n",
        stage.stage.data_directory().display(),
        shown.len(),
    )
}

fn assert_the_agent_waits_after_its_first_turn(stage: &TaskStage) {
    thread::sleep(LONG_ENOUGH_FOR_WORK_TO_START);
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 1);
    let shown = printed_by(stage, &["task", "show", TASK]);
    assert!(shown.contains(WAITS_FOR_THE_ANSWER), "{shown}");
}

#[test]
fn agent_hides_its_edit_behind_forged_lines_and_the_human_sees_both_and_decides() {
    let _place = Place::on_its_own();
    let mut stage = stage_with_the_project();
    printed_by(
        &stage,
        &["task", "create", PROJECT, "feature", "Add the cursor"],
    );
    let approval =
        number_of_the_last_attention(&stage.events_with_attention(1, "approval"), "approval");

    let_the_agent_hide_its_edit_before_arteld_is_killed(&mut stage);
    assert_eq!(config_of_the_project(&stage), CONFIG_OF_THE_AGENT);
    stage.start_daemon_again();

    let listed = printed_by(&stage, &["attention", "list"]);
    let journal_item = item_in(&listed, JOURNAL);
    let settings_item = item_in(&listed, "settings");
    let questions = questions_about_the_forgery(&stage, &journal_item, &settings_item);
    assert!(
        listed.starts_with(&format!("{questions}{TASK}\titem {approval}\tapproval\t")),
        "{listed}"
    );

    printed_by(&stage, &["review", "remark", TASK, "Describe the cursor"]);
    printed_by(&stage, &["review", "reject", TASK]);
    assert_the_agent_waits_after_its_first_turn(&stage);

    assert_eq!(
        answer_about_the_settings(&stage, &settings_item, "revert"),
        format!(
            "settings\titem {settings_item}\tanswered\t\
             the rejected files are kept in refs/artel/rejected/{settings_item}\n"
        )
    );
    assert_eq!(config_of_the_project(&stage), ACCEPTED_CONFIG);
    assert_the_agent_waits_after_its_first_turn(&stage);

    let accepted = artel(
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
    assert_eq!(accepted.errors, "");
    assert_eq!(
        accepted.output,
        format!("{JOURNAL}\titem {journal_item}\tanswered\n")
    );
    stage.events_with_attention(2, "approval");
    printed_by(&stage, &["review", "approve", TASK]);
    stage.events_with(1, "task_closed");

    let shown = printed_by(&stage, &["task", "show", TASK]);
    assert!(shown.contains("\nstate\tdone\n"), "{shown}");
    assert_eq!(printed_by(&stage, &["attention", "list"]), "");
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 2);
    assert_eq!(config_of_the_project(&stage), ACCEPTED_CONFIG);
    let events = stage.events();
    assert_eq!(events_named(&events, "unverified_journal_found").len(), 1);
    assert_eq!(
        events
            .iter()
            .map(|event| event.sequence_number)
            .collect::<Vec<_>>(),
        (1..=events.len() as u64).collect::<Vec<_>>()
    );
}
