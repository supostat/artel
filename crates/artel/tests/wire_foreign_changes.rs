#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod operator_calls;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use artel_proto::{ChoiceAboutFiles, Event, EventKind};
use daemon_stage::{Place, git, write_whole};
use operator_calls::{OperatorCall, write_the_programs_of_the_caller};
use task_console::{
    TASK, answer_about_the_settings, artel, arteld, item_about_the_settings,
    lines_of_the_branch_with_commits, number_of_the_last_attention, printed_by,
};
use task_stage::{PROJECT, SCRIPTED_AGENT, TaskStage, events_named, names_of, wait_until};

const LONG_ENOUGH_FOR_WORK_TO_START: Duration = Duration::from_secs(1);
const CONFIG_OF_THE_PROJECT: &str = "projects/web/config.toml";
const TEMPLATE: &str = "workflows/feature.toml";
const ACCEPTED_CONFIG: &str = "[gate]\ntimeout = \"5m\"\n";
const CONFIG_THE_AGENT_ASKS_FOR: &str =
    "[gate]\ntimeout = \"5m\"\n[safety]\nenv = [\"CURSOR_URL\"]\n";
const CONFIG_OF_THE_HUMAN: &str = "[gate]\ntimeout = \"7m\"\n";

const STEP_THE_HUMAN_APPROVES: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["sh check.sh"]
base_gate = false
approve = true
"#;

const CHECK_THAT_NEEDS_THE_VARIABLE: &str = r#"if test -z "$CURSOR_URL"; then
    echo "CURSOR_URL is not set"
    exit 1
fi
grep -q cursor feature.txt
"#;

const WAITS_FOR_THE_ANSWER: &str = "waits\tno new work starts until you answer about the \
                                    changed files with settings: look at them with \
                                    `artel attention list`\n";

#[derive(Debug, PartialEq, Eq)]
struct FilesWithSettings {
    config_of_the_project: String,
    template: String,
    shared_config: String,
}

impl FilesWithSettings {
    fn on_the_disk_of(stage: &TaskStage) -> Self {
        let data_directory = stage.stage.data_directory();
        Self {
            config_of_the_project: fs::read_to_string(data_directory.join(CONFIG_OF_THE_PROJECT))
                .unwrap(),
            template: fs::read_to_string(data_directory.join(TEMPLATE)).unwrap(),
            shared_config: stage.stage.shared_config(),
        }
    }
}

fn start_the_daemon_that_knows_the_variable(stage: &mut TaskStage) {
    let variables = [
        ("HOME", stage.stage.home_directory().into_os_string()),
        ("PATH", stage.stage.path_with_the_programs()),
        ("CURSOR_URL", OsString::from("https://cursor.example.com")),
    ];
    stage.start_daemon_again_with_only(&variables);
}

fn stage_with_the_project() -> TaskStage {
    let mut stage = TaskStage::with_one_agent(arteld(), "foreign-changes");
    write_the_programs_of_the_caller(&stage.stage, &stage.stage);
    stage.commit_into_repository("check.sh", CHECK_THAT_NEEDS_THE_VARIABLE);
    stage.write_project_config(ACCEPTED_CONFIG);
    stage.write_workflow("feature", STEP_THE_HUMAN_APPROVES);
    stage.stop_daemon();
    start_the_daemon_that_knows_the_variable(&mut stage);
    printed_by(
        &stage,
        &["project", "add", PROJECT, "web-repository", "--no-check"],
    );
    stage
}

fn beside_the_copies(stage: &TaskStage, name: &str) -> PathBuf {
    stage.copy_directory().with_file_name(name)
}

fn wait_until_the_agent_leaves(stage: &TaskStage, mark: &str) {
    let mark = beside_the_copies(stage, mark);
    wait_until(&format!("the mark {}", mark.display()), || mark.exists());
}

fn changed_files_in(listed: &str) -> Vec<&str> {
    listed
        .lines()
        .filter_map(|line| line.strip_prefix("\toutput\tchanged "))
        .collect()
}

fn work_of_the_task_after_a_while(stage: &TaskStage) -> Vec<String> {
    thread::sleep(LONG_ENOUGH_FOR_WORK_TO_START);
    names_of(&stage.events_of_the_task())
}

fn gates_finished_in(names: &[String]) -> usize {
    names.iter().filter(|name| *name == "gate_finished").count()
}

fn choices_about_the_files(events: &[Event]) -> Vec<Option<ChoiceAboutFiles>> {
    events
        .iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::UnacceptedFilesDecided { choice, .. } => Some(choice),
            _ => None,
        })
        .collect()
}

fn accepted_in_git(stage: &TaskStage, path: &str) -> String {
    let content = git(
        &stage.stage.data_directory(),
        &["show", &format!("HEAD:{path}")],
    );
    format!("{content}\n")
}

#[test]
fn agent_changes_everything_it_reaches_and_only_the_human_gives_the_changes_force() {
    let _place = Place::on_its_own();
    let mut stage = stage_with_the_project();
    let accepted_files = FilesWithSettings::on_the_disk_of(&stage);
    let main_before_the_task = git(&stage.repository(), &["rev-parse", "main"]);
    printed_by(
        &stage,
        &["task", "create", PROJECT, "feature", "Add the cursor"],
    );

    wait_until_the_agent_leaves(&stage, "everything-is-changed");
    let files_of_the_agent = FilesWithSettings::on_the_disk_of(&stage);
    let item = item_about_the_settings(&stage);
    let new_task = artel(
        &stage,
        &["task", "create", PROJECT, "feature", "Add another cursor"],
    );
    write_whole(&stage.root().join("item-of-the-question"), &item);
    let answer_of_the_agent = OperatorCall::named(&stage.stage, "the-agent");
    stage.events_with(1, "turn_ended");
    let work_before_the_first_answer = work_of_the_task_after_a_while(&stage);
    let shown_before_the_first_answer = printed_by(&stage, &["task", "show", TASK]);
    let first_question = printed_by(&stage, &["attention", "list"]);
    let reverted = answer_about_the_settings(&stage, &item, "revert");
    let files_after_the_revert = FilesWithSettings::on_the_disk_of(&stage);

    stage.events_with(2, "turn_ended");
    let work_before_the_second_answer = work_of_the_task_after_a_while(&stage);
    let second_question = printed_by(&stage, &["attention", "list"]);
    let second_item = item_about_the_settings(&stage);
    answer_about_the_settings(&stage, &second_item, "accept");
    let config_after_the_accept = accepted_in_git(&stage, CONFIG_OF_THE_PROJECT);
    stage.events_with_attention(1, "approval");
    wait_until_the_agent_leaves(&stage, "approval-is-written");

    stage.stop_daemon();
    start_the_daemon_that_knows_the_variable(&mut stage);
    let events_after_the_restart = stage.events();
    let listed_after_the_restart = printed_by(&stage, &["attention", "list"]);
    let shown_after_the_restart = printed_by(&stage, &["task", "show", TASK]);
    let finding = events_named(&events_after_the_restart, "foreign_lines_found")[0];
    let number_of_the_finding = finding.sequence_number.to_string();
    printed_by(
        &stage,
        &[
            "attention",
            "answer",
            "web/journal",
            &number_of_the_finding,
            "--option",
            "seen",
        ],
    );
    printed_by(&stage, &["review", "approve", TASK]);
    stage.events_with(2, "copy_script_finished");
    let shown_at_the_end = printed_by(&stage, &["task", "show", TASK]);

    let listed_before_the_edit = printed_by(&stage, &["attention", "list"]);
    stage.write_project_config(CONFIG_OF_THE_HUMAN);
    let listed_after_the_edit = printed_by(&stage, &["attention", "list"]);
    let events = stage.events();

    let shared_config = stage.stage.shared_config_file();
    let shared_config = shared_config.to_str().unwrap();
    assert_ne!(
        files_of_the_agent.config_of_the_project,
        accepted_files.config_of_the_project
    );
    assert_ne!(files_of_the_agent.template, accepted_files.template);
    assert_ne!(
        files_of_the_agent.shared_config,
        accepted_files.shared_config
    );
    assert_eq!(
        (new_task.exit_code, new_task.errors.as_str()),
        (
            Some(1),
            "artel: arteld refused: project `web` starts no new work until you answer about the \
             changed files with settings: look at them with `artel attention list`\n"
        )
    );
    assert_eq!(
        answer_of_the_agent,
        OperatorCall::refused_because("agent `scripted` of task web/1 started this command")
    );
    assert_eq!(work_before_the_first_answer.last().unwrap(), "turn_ended");
    assert!(
        shown_before_the_first_answer.contains(WAITS_FOR_THE_ANSWER),
        "{shown_before_the_first_answer}"
    );
    assert!(
        first_question.starts_with(&format!(
            "settings\titem {item}\tunaccepted_files\t\
             Files with settings changed while processes of artel worked: \
             agent `scripted` of task web/1. \
             The changes have no force until you answer. Every project waits for the answer. \
             Do you accept the changes?\n"
        )),
        "{first_question}"
    );
    assert_eq!(
        changed_files_in(&first_question),
        [shared_config, CONFIG_OF_THE_PROJECT, TEMPLATE]
    );
    for line_of_the_difference in [
        "\toutput\t+[agents.helper]\n",
        "\toutput\t+env = [\"CURSOR_URL\"]\n",
        "\toutput\t-approve = true\n",
    ] {
        assert!(
            first_question.contains(line_of_the_difference),
            "{first_question}"
        );
    }
    assert_eq!(
        reverted,
        format!(
            "settings\titem {item}\tanswered\t\
             the rejected files are kept in refs/artel/rejected/{item}\n"
        )
    );
    assert_eq!(files_after_the_revert, accepted_files);

    assert_eq!(gates_finished_in(&work_before_the_second_answer), 1);
    assert_eq!(work_before_the_second_answer.last().unwrap(), "turn_ended");
    assert_eq!(changed_files_in(&second_question), [CONFIG_OF_THE_PROJECT]);
    assert_eq!(config_after_the_accept, CONFIG_THE_AGENT_ASKS_FOR);

    let approval = number_of_the_last_attention(&events_after_the_restart, "approval");
    assert!(events_named(&events_after_the_restart, "step_approved").is_empty());
    assert!(
        shown_after_the_restart
            .starts_with("web/1\tAdd the cursor\nworkflow\tfeature\nstate\ton step implement\n"),
        "{shown_after_the_restart}"
    );
    assert!(
        listed_after_the_restart.starts_with(&format!(
            "web/journal\titem {number_of_the_finding}\tforeign_lines\t"
        )),
        "{listed_after_the_restart}"
    );
    assert!(
        listed_after_the_restart.contains(&format!("\nweb/1\titem {approval}\tapproval\t")),
        "{listed_after_the_restart}"
    );
    assert!(
        stage
            .body_text(finding)
            .contains("\"type\":\"step_approved\"")
    );

    assert_eq!(
        shown_at_the_end,
        format!(
            "web/1\tAdd the cursor\n\
             workflow\tfeature\n\
             state\tdone\n\
             turns\t2\n\
             copy\t{}\tbranch task/1-add-the-cursor\tbase {main_before_the_task}\n\
             {}\
             step\timplement\tpassed\tauto\trole implement\t\
             gate passed on attempt 2: sh check.sh\n\
             refused\tattention.answer\tagent scripted\t1, last at {}\n",
            stage.copy_directory().display(),
            lines_of_the_branch_with_commits(&stage, &["Add the cursor"]),
            events_named(&events, "operator_channel_refused")[0]
                .occurrence
                .time,
        )
    );
    assert_eq!(events_named(&events, "step_approved").len(), 1);
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 2);

    assert_eq!([listed_before_the_edit, listed_after_the_edit], ["", ""]);
    assert_eq!(
        accepted_in_git(&stage, CONFIG_OF_THE_PROJECT),
        CONFIG_OF_THE_HUMAN
    );
    assert_eq!(names_of(&events).last().unwrap(), "settings_changed");
    assert_eq!(
        choices_about_the_files(&events),
        [
            Some(ChoiceAboutFiles::Revert),
            Some(ChoiceAboutFiles::Accept)
        ]
    );
    assert_eq!(events_named(&events, "unaccepted_files_found").len(), 2);
    assert_eq!(events_named(&events, "foreign_lines_found").len(), 1);
    assert_eq!(
        events
            .iter()
            .map(|event| event.sequence_number)
            .collect::<Vec<_>>(),
        (1..=events.len() as u64).collect::<Vec<_>>()
    );
}
