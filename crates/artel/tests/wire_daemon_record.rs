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

use operator_calls::{let_go, write_the_programs_of_the_caller};
use task_console::{
    Printed, TASK, artel, arteld, item_in, number_of_the_last_attention, printed_by,
    warning_about_another_data_directory,
};
use task_stage::{PROJECT, SCRIPTED_AGENT, TaskStage, events_named, wait_until};

const LONG_ENOUGH_FOR_WORK_TO_START: Duration = Duration::from_secs(1);
const JOURNAL: &str = "web/journal";
const SECOND_TASK: &str = "web/2";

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
    let stage = TaskStage::with_one_agent(arteld(), "daemon-record");
    write_the_programs_of_the_caller(&stage.stage, &stage.stage);
    stage.write_workflow("feature", STEP_THE_HUMAN_APPROVES);
    printed_by(
        &stage,
        &["project", "add", PROJECT, "web-repository", "--no-check"],
    );
    stage
}

fn create_task(stage: &TaskStage, title: &str) -> Printed {
    artel(stage, &["task", "create", PROJECT, "feature", title])
}

fn listed_attention(stage: &TaskStage) -> String {
    printed_by(stage, &["attention", "list"])
}

fn answer_about_the_journal(stage: &TaskStage, item: &str, option: &str) -> Printed {
    artel(
        stage,
        &["attention", "answer", JOURNAL, item, "--option", option],
    )
}

fn wait_until_the_agent_leaves(stage: &TaskStage, mark: &str) {
    let mark = stage.copy_directory().with_file_name(mark);
    wait_until(&format!("the mark {}", mark.display()), || mark.exists());
}

fn kill_and_start_again(stage: &mut TaskStage) {
    stage.kill_daemon();
    stage.start_daemon_again();
}

fn other_data(stage: &TaskStage) -> PathBuf {
    stage.root().join("other-data")
}

fn count_of(stage: &TaskStage, kind_name: &str) -> usize {
    events_named(&stage.events(), kind_name).len()
}

fn assert_done(printed: &Printed, output: &str) {
    assert_eq!(printed.errors, "");
    assert_eq!(printed.output, output);
    assert_eq!(printed.exit_code, Some(0));
}

fn assert_refused(printed: &Printed, reason: &str) {
    assert_eq!(printed.errors, format!("artel: arteld refused: {reason}\n"));
    assert_eq!(printed.output, "");
    assert_eq!(printed.exit_code, Some(1));
}

fn approval_forged_after_the_ledger_is_removed_is_taken_out(stage: &mut TaskStage) {
    let approval =
        number_of_the_last_attention(&stage.events_with_attention(1, "approval"), "approval");
    listed_attention(stage);
    let_go(&stage.stage, "the-first-approval-is-asked");
    wait_until_the_agent_leaves(stage, "the-ledger-is-removed");

    kill_and_start_again(stage);

    let listed = listed_attention(stage);
    let item = item_in(&listed, JOURNAL);
    assert!(
        listed.starts_with(&format!(
            "{JOURNAL}\titem {item}\tforeign_lines\t\
             Something other than arteld changed the journal of project `web`. \
             Have you looked at what was found?\n\
             \toption seen\tI have looked at it\n"
        )),
        "{listed}"
    );
    assert!(listed.contains("\"type\":\"step_approved\""), "{listed}");
    assert!(
        listed.contains(&format!("\n{TASK}\titem {approval}\tapproval\t")),
        "{listed}"
    );
    assert_eq!(count_of(stage, "step_approved"), 0);
    assert_done(
        &answer_about_the_journal(stage, &item, "seen"),
        &format!("{JOURNAL}\titem {item}\tanswered\n"),
    );
}

fn approval_forged_after_the_record_is_removed_waits_for_the_human(stage: &mut TaskStage) {
    printed_by(stage, &["review", "remark", TASK, "Describe the cursor"]);
    printed_by(stage, &["review", "reject", TASK]);
    stage.events_with_attention(2, "approval");
    listed_attention(stage);
    let_go(&stage.stage, "the-second-approval-is-asked");
    wait_until_the_agent_leaves(stage, "the-record-is-removed");

    kill_and_start_again(stage);

    thread::sleep(LONG_ENOUGH_FOR_WORK_TO_START);
    let listed = listed_attention(stage);
    let item = item_in(&listed, JOURNAL);
    assert!(
        listed.starts_with(&format!(
            "{JOURNAL}\titem {item}\tunverified_journal\t\
             arteld cannot verify the journal of project `web` in the data directory {}: \
             arteld has no record of where this journal ended. \
             New work and the closing of tasks wait for your answer. \
             Do you accept the journal as it is now?\n\
             \toption accept\tAccept the journal\n",
            stage.stage.data_directory().display()
        )),
        "{listed}"
    );
    assert_eq!(count_of(stage, "step_approved"), 1);
    assert_eq!(count_of(stage, "task_closed"), 0);
    let shown = printed_by(stage, &["task", "show", TASK]);
    assert!(shown.contains(WAITS_FOR_THE_ANSWER), "{shown}");
    assert_refused(
        &create_task(stage, "Add the pages"),
        "project `web` starts no new work until you answer about its journal, \
         which arteld cannot verify: look at it with `artel attention list`",
    );
    assert_refused(
        &answer_about_the_journal(stage, &item, "seen"),
        &format!("the journal of project `web`: item {item} has no option `seen`"),
    );

    assert_done(
        &answer_about_the_journal(stage, &item, "accept"),
        &format!("{JOURNAL}\titem {item}\tanswered\n"),
    );
    stage.events_with(1, "task_closed");
    let shown = printed_by(stage, &["task", "show", TASK]);
    assert!(shown.contains("\nstate\tdone\n"), "{shown}");
    assert_eq!(listed_attention(stage), "");
}

fn data_directory_named_by_the_agent_is_put_back_by_the_human(stage: &TaskStage) {
    let accepted_config = stage.stage.shared_config();
    assert_eq!(create_task(stage, "Add the pages").exit_code, Some(0));

    wait_until_the_agent_leaves(stage, "the-data-is-moved");

    let other_data = other_data(stage);
    let warning = warning_about_another_data_directory(&stage.stage, other_data.to_str().unwrap());
    let listed = artel(stage, &["attention", "list"]);
    assert_eq!(listed.errors, warning);
    assert!(
        listed
            .output
            .contains(&format!("\toutput\t+data_dir = {other_data:?}\n")),
        "{}",
        listed.output
    );
    let item = item_in(&listed.output, "settings");
    let reverted = artel(
        stage,
        &[
            "attention",
            "answer",
            "settings",
            &item,
            "--option",
            "revert",
        ],
    );
    assert_eq!(reverted.errors, warning);
    assert_eq!(
        reverted.output,
        format!(
            "settings\titem {item}\tanswered\t\
             the rejected files are kept in refs/artel/rejected/{item}\n"
        )
    );
    assert_eq!(stage.stage.shared_config(), accepted_config);
    assert_eq!(listed_attention(stage), "");
}

fn data_directory_named_by_the_agent_stops_the_next_start(stage: &mut TaskStage) {
    let accepted_config = stage.stage.shared_config();
    let_go(&stage.stage, "the-config-is-back");
    wait_until_the_agent_leaves(stage, "the-data-is-moved-again");
    stage.kill_daemon();
    let events_before_the_refusal = stage.events();

    let refused = stage.stage.daemon_that_does_not_start();

    assert!(!refused.status.success());
    assert!(
        refused.printed_errors.starts_with(&format!(
            "arteld: by the shared config the data directory is {}, \
             but arteld keeps its data in {}: ",
            other_data(stage).display(),
            stage.stage.data_directory().display()
        )),
        "{}",
        refused.printed_errors
    );
    assert_eq!(stage.events(), events_before_the_refusal);

    fs::write(stage.stage.shared_config_file(), accepted_config).unwrap();
    stage.start_daemon_again();
    let listed = listed_attention(stage);
    assert!(!listed.contains("settings\titem "), "{listed}");
    assert!(!listed.contains(JOURNAL), "{listed}");
}

#[test]
fn agent_corrupts_the_journal_and_the_config_before_a_kill_and_the_human_decides() {
    let mut stage = stage_with_the_project();
    assert_eq!(create_task(&stage, "Add the cursor").exit_code, Some(0));

    approval_forged_after_the_ledger_is_removed_is_taken_out(&mut stage);
    approval_forged_after_the_record_is_removed_waits_for_the_human(&mut stage);
    data_directory_named_by_the_agent_is_put_back_by_the_human(&stage);
    data_directory_named_by_the_agent_stops_the_next_start(&mut stage);

    stage.events_with_attention(3, "approval");
    printed_by(&stage, &["review", "approve", SECOND_TASK]);
    stage.events_with(2, "task_closed");
    let shown = printed_by(&stage, &["task", "show", SECOND_TASK]);
    assert!(shown.contains("\nstate\tdone\n"), "{shown}");
    assert!(!other_data(&stage).exists());
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 4);
    let events = stage.events();
    assert_eq!(
        events
            .iter()
            .map(|event| event.sequence_number)
            .collect::<Vec<_>>(),
        (1..=events.len() as u64).collect::<Vec<_>>()
    );
}
