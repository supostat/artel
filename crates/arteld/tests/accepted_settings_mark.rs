mod daemon_stage;
mod forged_lines;
mod living_agent;
mod task_client;
mod task_stage;

use std::fs;
use std::path::{Path, PathBuf};

use artel_core::data_directory::{AcceptedFiles, DataDirectory};
use artel_core::settings::SharedConfig;
use artel_proto::{Event, EventKind, ListedAttention, Occurrence, OperatorClient};
use daemon_stage::{DaemonStage, git, write};
use forged_lines::directory_of_the_journal;
use living_agent::{
    CONFIG_OF_THE_PROJECT, LONGER_GATE, NEIGHBOUR, SOMEBODY_HIDDEN, StageWithALivingAgent,
    TEMPLATE, asked, options_of,
};
use rustix::process::Signal;
use task_client::{
    accept_the_changed_files, answer_about_the_files, client_with_the_project, created_task,
    question_about_the_files, soon,
};
use task_stage::{PROJECT, TaskStage, events_named};
use toml_edit::DocumentMut;

const TEMPLATE_OF_THE_AGENT: &str = "name = \"feature\"\n# by the agent\n";
const WRITTEN_AFTER_THE_PROJECT: &str = "web-planted";
const SOMEBODY_UNKNOWN: &str = "somebody no journal tells about";

impl StageWithALivingAgent {
    fn hide_the_project_and_change_the_template(&self) {
        remove_the_journal_of(&self.stage, PROJECT);
        self.leave_the_project_out_of_the_shared_config();
        self.write(TEMPLATE, TEMPLATE_OF_THE_AGENT);
    }

    fn leave_the_project_out_of_the_shared_config(&self) {
        let mut config: DocumentMut = self.stage.stage.shared_config().parse().unwrap();
        config["projects"]
            .as_table_like_mut()
            .unwrap()
            .remove(PROJECT)
            .unwrap();
        write(&self.stage.stage.shared_config_file(), &config.to_string());
    }

    async fn restarted(&mut self) -> OperatorClient {
        self.stage.stop_daemon();
        self.started_again().await
    }

    async fn assert_revert_puts_back_the_project_and_the_template(&mut self) {
        let accepted_config = self.stage.stage.shared_config();
        let accepted_template = self.text(TEMPLATE);
        self.stage.kill_daemon();
        self.hide_the_project_and_change_the_template();

        let mut client = self.started_again().await;
        let question = asked(&mut client).await;
        answer_about_the_files(&mut client, "revert").await.unwrap();

        assert_asked_beside_somebody_hidden(&question);
        assert_eq!(self.stage.stage.shared_config(), accepted_config);
        assert_eq!(self.text(TEMPLATE), accepted_template);
    }
}

fn remove_the_journal_of(stage: &TaskStage, project: &str) {
    fs::remove_dir_all(directory_of_the_journal(stage, project)).unwrap();
}

fn file_with_the_mark(stage: &DaemonStage) -> PathBuf {
    stage.daemon_record().directory().join("accepted-settings")
}

fn assert_asked_beside_somebody_hidden(question: &ListedAttention) {
    assert!(
        question.question.starts_with(&format!(
            "Files with settings changed while processes of artel worked: {SOMEBODY_HIDDEN}. "
        )),
        "{}",
        question.question
    );
    assert_eq!(options_of(question), ["accept", "revert"]);
}

fn assert_the_mark_tells_what_lies_on_the_disk(stage: &DaemonStage) {
    let mark = stage.daemon_record().accepted_settings().unwrap();
    let data_directory = DataDirectory::at(stage.data_directory());
    let files_on_the_disk = AcceptedFiles::taken_from_the_disk(&data_directory).unwrap();
    assert_eq!(mark.files_sha256, files_on_the_disk.sha256());
    assert_eq!(mark.revision, stage.data_revision());
    assert_eq!(
        mark.shared_config_sha256,
        SharedConfig::on_the_disk(&stage.config_directory()).sha256()
    );
}

async fn assert_a_kill_leaves_nothing_to_ask_about(stage: &mut TaskStage, projects: &[&str]) {
    stage.kill_daemon();
    assert_the_mark_tells_what_lies_on_the_disk(&stage.stage);
    let mark = stage.stage.daemon_record().accepted_settings().unwrap();
    for project in projects {
        let events = stage.events_of(project);
        let recorded = events_named(&events, "settings_changed").pop().unwrap();
        assert!(recorded.occurrence.time <= mark.accepted_at);
        remove_the_journal_of(stage, project);
    }

    stage.start_daemon_again();
    let mut client = client_of(&stage.stage.operator_socket()).await;

    assert_eq!(question_about_the_files(&mut client).await, None);
}

async fn client_of(socket: &Path) -> OperatorClient {
    soon(OperatorClient::connect(socket)).await.unwrap()
}

#[tokio::test]
async fn mark_tells_what_the_human_accepted_by_an_answer() {
    let (mut living, mut client) = StageWithALivingAgent::between_its_turns().await;
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    accept_the_changed_files(&mut client).await;

    assert_a_kill_leaves_nothing_to_ask_about(&mut living.stage, &[PROJECT]).await;
}

#[tokio::test]
async fn mark_tells_what_was_accepted_without_a_question() {
    let mut stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "single_turn");
    let mut client = client_with_the_project(&stage).await;
    stage.write_project_config(LONGER_GATE);
    assert_eq!(question_about_the_files(&mut client).await, None);

    assert_a_kill_leaves_nothing_to_ask_about(&mut stage, &[PROJECT]).await;
}

#[tokio::test]
async fn mark_tells_about_an_added_project() {
    let mut living = StageWithALivingAgent::beside_a_neighbour().await;

    assert_a_kill_leaves_nothing_to_ask_about(&mut living.stage, &[PROJECT, NEIGHBOUR]).await;
}

#[tokio::test]
async fn mark_tells_what_was_accepted_at_the_start() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.stop_daemon();
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    living.add_to_the_shared_config("# by the human\n");
    let _client = living.started_again().await;

    assert_a_kill_leaves_nothing_to_ask_about(&mut living.stage, &[PROJECT]).await;
}

#[tokio::test]
async fn mark_stays_as_it_was_while_the_question_is_open() {
    let (mut living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let mark = file_with_the_mark(&living.stage.stage);
    let before_the_question = fs::read(&mark).unwrap();

    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    asked(&mut client).await;
    let beside_a_running_arteld = fs::read(&mark).unwrap();
    living.stage.kill_daemon();
    let mut client = living.started_again().await;
    asked(&mut client).await;
    let after_a_kill = fs::read(&mark).unwrap();
    living.stage.stop_daemon();

    assert_eq!(beside_a_running_arteld, before_the_question);
    assert_eq!(after_a_kill, before_the_question);
    assert_eq!(fs::read(&mark).unwrap(), before_the_question);
}

#[tokio::test]
async fn project_added_beside_an_open_question_is_marked_without_the_edit() {
    let (mut living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let before_the_question = living.stage.stage.daemon_record().accepted_settings();
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    asked(&mut client).await;

    let repository = living.stage.stage.repository("docs-repository");
    soon(client.add_project(NEIGHBOUR, &repository))
        .await
        .unwrap();
    living.stage.kill_daemon();
    let mark = living.stage.stage.daemon_record().accepted_settings();
    for project in [PROJECT, NEIGHBOUR] {
        remove_the_journal_of(&living.stage, project);
    }
    let mut client = living.started_again().await;
    let question = asked(&mut client).await;

    let (before_the_question, mark) = (before_the_question.unwrap(), mark.unwrap());
    assert_eq!(mark.files_sha256, before_the_question.files_sha256);
    assert_eq!(
        mark.shared_config_sha256,
        SharedConfig::on_the_disk(&living.stage.stage.config_directory()).sha256()
    );
    assert_eq!(options_of(&question), ["accept", "revert"]);
    assert!(
        question
            .output
            .unwrap()
            .starts_with(&format!("added {CONFIG_OF_THE_PROJECT}\n"))
    );
    assert_eq!(soon(client.list_projects()).await.unwrap().len(), 2);
}

#[tokio::test]
async fn verified_journal_is_believed_when_the_mark_is_older() {
    let (mut living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let mark = file_with_the_mark(&living.stage.stage);
    let older_mark = fs::read(&mark).unwrap();
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    accept_the_changed_files(&mut client).await;
    living.stage.kill_daemon();
    fs::write(&mark, older_mark).unwrap();

    let mut client = living.started_again().await;

    assert_eq!(question_about_the_files(&mut client).await, None);
    assert_the_mark_tells_what_lies_on_the_disk(&living.stage.stage);
}

#[tokio::test]
async fn mark_is_believed_when_the_journal_of_a_removed_project_is_older() {
    let (mut living, mut client) = StageWithALivingAgent::between_its_turns().await;
    living.leave_the_project_out_of_the_shared_config();
    accept_the_changed_files(&mut client).await;
    living.stage.kill_daemon();
    let journal = directory_of_the_journal(&living.stage, PROJECT);
    let journal_put_away = living.stage.root().join("journal-put-away");
    fs::rename(&journal, &journal_put_away).unwrap();
    let mut client = living.started_again().await;
    living.write(TEMPLATE, "name = \"feature\"\n# by the human\n");
    let without_projects = question_about_the_files(&mut client).await;
    living.stage.kill_daemon();
    fs::rename(&journal_put_away, &journal).unwrap();

    let mut client = living.started_again().await;

    assert_eq!(without_projects, None);
    assert_eq!(question_about_the_files(&mut client).await, None);
    assert_eq!(living.events_named("unverified_journal_found").len(), 0);
    let mark = living.stage.stage.daemon_record().accepted_settings();
    assert_eq!(
        living
            .events_named("settings_changed")
            .pop()
            .unwrap()
            .occurrence
            .kind,
        EventKind::SettingsChanged {
            shared_config_sha256: None,
            accepted_files_sha256: Some(mark.unwrap().files_sha256),
        }
    );
}

#[tokio::test]
async fn journal_without_the_accepted_shared_config_does_not_tell_that_there_was_none() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    let journal_that_appeared = directory_of_the_journal(&living.stage, WRITTEN_AFTER_THE_PROJECT);
    write(&journal_that_appeared.join("2020-01-01.jsonl"), "");
    let _client = living.restarted().await;
    living.stage.stop_daemon();
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    let mut client = living.started_again().await;
    created_task(&mut client, "feature").await;
    living.stage.events_with(2, "turn_started");
    living.stage.kill_daemon();
    let events_of_the_planted = living.stage.events_of(WRITTEN_AFTER_THE_PROJECT);
    let accepted_config = living.stage.stage.shared_config();
    fs::remove_file(file_with_the_mark(&living.stage.stage)).unwrap();
    living.add_to_the_shared_config("# by the agent\n");

    let mut client = living.started_again().await;
    let question = asked(&mut client).await;
    answer_about_the_files(&mut client, "revert").await.unwrap();

    assert!(matches!(
        events_named(&events_of_the_planted, "settings_changed")[..],
        [Event {
            occurrence: Occurrence {
                kind: EventKind::SettingsChanged {
                    shared_config_sha256: None,
                    accepted_files_sha256: Some(_),
                },
                ..
            },
            ..
        }]
    ));
    assert_eq!(options_of(&question), ["accept", "revert"]);
    assert_eq!(living.stage.stage.shared_config(), accepted_config);
}

#[tokio::test]
async fn project_hidden_beside_the_verified_journal_of_a_neighbour_is_put_back_by_revert() {
    let mut living = StageWithALivingAgent::beside_a_neighbour().await;

    living
        .assert_revert_puts_back_the_project_and_the_template()
        .await;
}

#[tokio::test]
async fn only_project_hidden_with_its_journal_is_put_back_by_revert() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;

    living
        .assert_revert_puts_back_the_project_and_the_template()
        .await;
}

#[tokio::test]
async fn hidden_project_can_only_be_accepted_when_git_lost_the_accepted_shared_config() {
    let mut living = StageWithALivingAgent::beside_a_neighbour().await;
    living.stage.kill_daemon();
    living.hide_the_project_and_change_the_template();
    git(
        &living.stage.stage.data_directory(),
        &["update-ref", "-d", "refs/artel/shared-config"],
    );

    let mut client = living.started_again().await;
    let question = asked(&mut client).await;

    assert!(
        question.question.starts_with(&format!(
            "arteld cannot tell what changed in the files with settings: \
             the accepted text of {} is lost: ",
            living.name_of_the_shared_config()
        )),
        "{}",
        question.question
    );
    assert_eq!(options_of(&question), ["accept"]);
    let events_of_the_neighbour = living.stage.events_of(NEIGHBOUR);
    let found = events_named(&events_of_the_neighbour, "unaccepted_files_found");
    let EventKind::UnacceptedFilesFound { at_work, .. } = &found[0].occurrence.kind else {
        panic!("the event tells who worked: {found:#?}");
    };
    assert_eq!(at_work, &[SOMEBODY_UNKNOWN]);
}

#[tokio::test]
async fn clean_stop_in_the_verified_journal_of_a_neighbour_leaves_nobody_hidden() {
    let mut living = StageWithALivingAgent::beside_a_neighbour().await;
    living.stage.stop_daemon();
    living.hide_the_project_and_change_the_template();

    let mut client = living.started_again().await;

    assert_eq!(question_about_the_files(&mut client).await, None);
    assert_eq!(living.stage.stage.uncommitted_changes_of_data(), "");
}

#[tokio::test]
async fn shared_config_that_appeared_after_the_accepted_absence_needs_no_question() {
    let stage = DaemonStage::new(env!("CARGO_BIN_EXE_arteld"));
    let default_data_directory = stage.home_directory().join(".local/share/artel");
    fs::remove_file(stage.shared_config_file()).unwrap();
    stage
        .start_daemon_with_data_in(&default_data_directory)
        .stop_with(Signal::KILL);
    let mark = fs::read_to_string(file_with_the_mark(&stage)).unwrap();
    let repository = stage.repository("web-repository");
    stage.write_shared_config_with_data_in(
        &default_data_directory,
        &format!("[projects.{PROJECT}]\npath = {repository:?}\n"),
    );

    let _daemon = stage.start_daemon_with_data_in(&default_data_directory);
    let mut client = client_of(&DataDirectory::at(&default_data_directory).operator_socket()).await;

    assert_eq!(mark.lines().last(), Some("none"));
    assert_eq!(question_about_the_files(&mut client).await, None);
    assert_eq!(soon(client.list_projects()).await.unwrap().len(), 1);
}
