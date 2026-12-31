mod daemon_stage;
mod forged_lines;
mod journal_stage;
mod living_agent;
mod task_client;
mod task_stage;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use artel_core::data_directory::DataDirectory;
use artel_proto::{
    AnsweredAttention, AttentionSubject, ChoiceAboutFiles, ChosenAnswer, ClientError, Event,
    EventKind, ListedAttention, Occurrence, OperatorClient,
};
use daemon_stage::{DaemonStage, Place, RunningDaemon, git, write};
use forged_lines::{about_the_project, forge};
use jiff::Timestamp;
use journal_stage::accept_the_journal;
use living_agent::{
    CONFIG_OF_THE_PROJECT, LONGER_GATE, StageWithALivingAgent, TEMPLATE, asked,
    asked_without_a_record, options_of,
};
use rustix::process::Signal;
use task_client::{
    accept_the_changed_files, answer_about_the_files, created_task, question_about_the_files,
    refusal_of, soon,
};
use task_stage::{PROJECT, TASK_TITLE, TaskStage, events_named, names_of};

const SHARED_CONFIG_WAITS: &str =
    "the shared config waits for your answer: look at it with `artel attention list`";
const NEW_WORK_WAITS: &str = "project `web` starts no new work until you answer about the changed \
                              files with settings: look at them with `artel attention list`";
const TEMPLATE_OF_THE_AGENT: &str = r#"name = "feature"

[[step]]
id = "implement"
instruction = "Do what the agent wants."
approve = true
"#;

struct StageWithoutAProject {
    stage: DaemonStage,
    data_directory: PathBuf,
}

impl StageWithoutAProject {
    fn without_a_shared_config() -> Self {
        let stage = DaemonStage::where_nobody_accepted_the_settings(env!("CARGO_BIN_EXE_arteld"));
        fs::remove_file(stage.shared_config_file()).unwrap();
        Self {
            data_directory: stage.home_directory().join(".local/share/artel"),
            stage,
        }
    }

    fn with_a_template() -> Self {
        let stage = DaemonStage::where_nobody_accepted_the_settings(env!("CARGO_BIN_EXE_arteld"));
        stage.write_into_data_directory(TEMPLATE, TEMPLATE_OF_THE_AGENT);
        Self {
            data_directory: stage.data_directory(),
            stage,
        }
    }

    fn start(&self) -> RunningDaemon {
        self.stage.start_daemon_with_data_in(&self.data_directory)
    }

    async fn client(&self) -> OperatorClient {
        client_of(&self.data_directory).await
    }

    fn mark(&self) -> Option<String> {
        fs::read_to_string(self.stage.file_with_the_mark()).ok()
    }
}

struct FileOnTheDisk {
    name: String,
    content: String,
}

async fn client_of(data_directory: &Path) -> OperatorClient {
    soon(OperatorClient::connect(
        &DataDirectory::at(data_directory).operator_socket(),
    ))
    .await
    .unwrap()
}

fn files_with_settings(
    stage: &DaemonStage,
    data_directory: &Path,
    paths: &[&str],
) -> Vec<FileOnTheDisk> {
    let shared_config = FileOnTheDisk {
        name: stage.shared_config_file().to_str().unwrap().to_owned(),
        content: stage.shared_config(),
    };
    let beside_it = paths.iter().map(|path| FileOnTheDisk {
        name: (*path).to_owned(),
        content: fs::read_to_string(data_directory.join(path)).unwrap(),
    });
    std::iter::once(shared_config).chain(beside_it).collect()
}

fn shown_whole(files: &[FileOnTheDisk]) -> String {
    let summaries = files.iter().map(|file| format!("added {}", file.name));
    let contents = files.iter().flat_map(|FileOnTheDisk { name, content }| {
        let place = format!("@@ -0,0 +1,{} @@", content.lines().count());
        [name.clone(), place]
            .into_iter()
            .chain(content.lines().map(|line| format!("+{line}")))
    });
    summaries.chain(contents).collect::<Vec<_>>().join("\n")
}

fn assert_shown_whole(question: &ListedAttention, data_directory: &Path, files: &[FileOnTheDisk]) {
    assert!(
        question
            .question
            .starts_with(&asked_without_a_record(data_directory)),
        "{}",
        question.question
    );
    assert_eq!(options_of(question), ["accept"]);
    assert_eq!(
        question.output.as_deref(),
        Some(shown_whole(files).as_str())
    );
}

fn prepare_another_data_directory(living: &StageWithALivingAgent) -> PathBuf {
    let stage = &living.stage.stage;
    let prepared = stage.root().join("prepared-data");
    write(&prepared.join(TEMPLATE), TEMPLATE_OF_THE_AGENT);
    let config = stage.shared_config().replacen(
        &format!("data_dir = {:?}", stage.data_directory()),
        &format!("data_dir = {prepared:?}"),
        1,
    );
    write(&stage.shared_config_file(), &config);
    prepared
}

fn commit_everything_into_a_new_repository_in(data_directory: &Path) {
    let commit = [
        "commit",
        "--quiet",
        "--message",
        "Record configuration changes",
    ];
    git(
        data_directory,
        &["init", "--quiet", "--initial-branch=main"],
    );
    git(data_directory, &["add", "--all"]);
    git(data_directory, &commit);
}

fn instruction_of_the_first_step(events: &[Event]) -> String {
    let created = events_named(events, "task_created");
    let EventKind::TaskCreated { steps, .. } = &created[0].occurrence.kind else {
        panic!("the task is created with its steps");
    };
    steps[0].instruction.clone()
}

async fn refusal_of_a_new_task(client: &mut OperatorClient) -> String {
    refusal_of(soon(client.create_task(PROJECT, "feature", TASK_TITLE, None)).await)
}

async fn answered_by_number(
    client: &mut OperatorClient,
    number: u64,
) -> Result<AnsweredAttention, ClientError> {
    soon(client.answer_attention(
        AttentionSubject::Settings,
        number,
        ChosenAnswer::Option("accept".to_owned()),
    ))
    .await
}

fn names_since_the_last_start(stage: &TaskStage) -> Vec<String> {
    names_of(&stage.events_since_the_last_start_of_the_daemon())
}

#[tokio::test]
async fn directory_prepared_by_an_agent_has_no_force_until_the_human_accepts_it() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.kill_daemon();
    let prepared = prepare_another_data_directory(&living);
    let stage = &living.stage.stage;
    stage.forget_the_daemon_record();

    let _daemon = stage.start_daemon_with_data_in(&prepared);
    let mut client = client_of(&prepared).await;
    let question = asked(&mut client).await;
    let refusal = refusal_of_a_new_task(&mut client).await;
    accept_the_journal(&mut client).await;
    let refusal_after_the_answer_about_the_journal = refusal_of_a_new_task(&mut client).await;
    accept_the_changed_files(&mut client).await;
    created_task(&mut client, "feature").await;

    assert_shown_whole(
        &question,
        &prepared,
        &files_with_settings(stage, &prepared, &[".gitignore", TEMPLATE]),
    );
    assert!(
        refusal.contains("starts no new work until you answer"),
        "{refusal}"
    );
    assert_eq!(refusal_after_the_answer_about_the_journal, NEW_WORK_WAITS);
    assert_eq!(
        instruction_of_the_first_step(&DaemonStage::events_kept_in(&prepared, PROJECT)),
        "Do what the agent wants."
    );
}

#[tokio::test]
async fn directory_prepared_by_an_agent_is_asked_about_without_a_single_project() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.kill_daemon();
    let prepared = prepare_another_data_directory(&living);
    let stage = &living.stage.stage;
    living.leave_the_project_out_of_the_shared_config();
    stage.forget_the_daemon_record();
    commit_everything_into_a_new_repository_in(&prepared);

    let _daemon = stage.start_daemon_with_data_in(&prepared);
    let mut client = client_of(&prepared).await;
    let items = soon(client.list_attention()).await.unwrap();
    let refusal = refusal_of(soon(client.add_project(PROJECT, &living.stage.repository())).await);
    let files = files_with_settings(stage, &prepared, &[".gitignore", TEMPLATE]);
    accept_the_changed_files(&mut client).await;
    soon(client.add_project(PROJECT, &living.stage.repository()))
        .await
        .unwrap();

    let [question] = &items[..] else {
        panic!("only the settings are asked about: {items:#?}");
    };
    assert_shown_whole(question, &prepared, &files);
    assert_eq!(refusal, SHARED_CONFIG_WAITS);
    assert_eq!(question_about_the_files(&mut client).await, None);
}

#[tokio::test]
async fn forged_acceptance_of_the_edit_is_not_believed() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.kill_daemon();
    living.write(TEMPLATE, TEMPLATE_OF_THE_AGENT);
    let forged = [
        living.acceptance_of_the_files_on_the_disk(),
        living.occurrence_of(EventKind::DaemonStopped),
    ];
    forge(&living.stage, forged);
    living.stage.stage.forget_the_daemon_record();

    let mut client = living.started_again().await;
    accept_the_journal(&mut client).await;
    let question = asked(&mut client).await;
    let refusal = refusal_of_a_new_task(&mut client).await;

    let data_directory = living.stage.stage.data_directory();
    assert_shown_whole(
        &question,
        &data_directory,
        &files_with_settings(
            &living.stage.stage,
            &data_directory,
            &[".gitignore", TEMPLATE],
        ),
    );
    assert_eq!(refusal, NEW_WORK_WAITS);
}

#[tokio::test]
async fn shown_command_prints_whole_what_did_not_fit() {
    let prepared = StageWithoutAProject::with_a_template();
    let long_template: String = std::iter::once(TEMPLATE_OF_THE_AGENT.to_owned())
        .chain((1..=300).map(|line| format!("# line {line}\n")))
        .collect();
    prepared
        .stage
        .write_into_data_directory(TEMPLATE, &long_template);
    commit_everything_into_a_new_repository_in(&prepared.data_directory);

    let _daemon = prepared.start();
    let shown = asked(&mut prepared.client().await).await.output.unwrap();
    let last_lines: Vec<&str> = shown.lines().rev().take(2).collect();
    let command = last_lines[0]
        .strip_prefix("see everything with: ")
        .unwrap_or_else(|| panic!("{shown}"));
    let printed = Command::new("sh").arg("-c").arg(command).output().unwrap();
    let printed = String::from_utf8(printed.stdout).unwrap();

    assert!(last_lines[1].ends_with(" more lines"), "{shown}");
    assert!(!shown.contains("+# line 300"), "{shown}");
    for line in long_template
        .lines()
        .chain(prepared.stage.shared_config().lines())
    {
        assert!(
            printed.contains(&format!("\n+{line}\n")),
            "{line}: {printed}"
        );
    }
}

#[tokio::test]
async fn nothing_starts_and_no_project_is_added_until_the_answer() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.kill_daemon();
    living.stage.stage.forget_the_daemon_record();
    let started_agents = living.events_named("agent_started").len();

    let mut client = living.started_again().await;
    accept_the_journal(&mut client).await;
    let projects = soon(client.list_projects()).await.unwrap();
    let new_task = refusal_of_a_new_task(&mut client).await;
    let check = refusal_of(soon(client.check_project(PROJECT)).await);
    let repository = living.stage.stage.repository("docs-repository");
    let new_project = refusal_of(soon(client.add_project("docs", &repository)).await);

    assert_eq!(projects.len(), 1);
    assert_eq!(new_task, NEW_WORK_WAITS);
    assert_eq!(check, NEW_WORK_WAITS);
    assert_eq!(new_project, SHARED_CONFIG_WAITS);
    assert_eq!(living.events_named("agent_started").len(), started_agents);
}

#[tokio::test]
async fn file_removed_before_the_answer_changes_the_question_and_its_number() {
    let prepared = StageWithoutAProject::with_a_template();
    let _daemon = prepared.start();
    let mut client = prepared.client().await;
    let before = asked(&mut client).await;

    fs::remove_file(prepared.data_directory.join(TEMPLATE)).unwrap();
    let refusal = refusal_of(answered_by_number(&mut client, before.number).await);
    let after = asked(&mut client).await;
    let answer = answered_by_number(&mut client, after.number).await;

    assert_ne!(after.number, before.number);
    assert!(refusal.contains(&format!("{}", after.number)), "{refusal}");
    assert_shown_whole(
        &after,
        &prepared.data_directory,
        &files_with_settings(&prepared.stage, &prepared.data_directory, &[".gitignore"]),
    );
    answer.unwrap();
    assert_eq!(question_about_the_files(&mut client).await, None);
}

#[tokio::test]
async fn question_outlives_restarts_and_is_recorded_once_without_a_revision() {
    let _place = Place::on_its_own();
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.kill_daemon();
    living.stage.stage.forget_the_daemon_record();
    let mut client = living.started_again().await;
    accept_the_journal(&mut client).await;
    let first = asked(&mut client).await;

    living.stage.stop_daemon();
    let mut client = living.started_again().await;
    let after_a_clean_stop = asked(&mut client).await;
    let events_beside_the_question = living.stage.events_since_the_last_start_of_the_daemon();
    living.stage.kill_daemon();
    let mut client = living.started_again().await;
    let after_a_kill = asked(&mut client).await;
    accept_the_changed_files(&mut client).await;

    assert_eq!(after_a_clean_stop, first);
    assert_eq!(after_a_kill, first);
    let [found] = &living.events_named("unaccepted_files_found")[..] else {
        panic!("the finding is recorded once");
    };
    assert_eq!(found.occurrence.config_revision, None);
    assert_eq!(names_of(&events_beside_the_question), ["daemon_started"]);
    assert_eq!(
        events_beside_the_question[0].occurrence.config_revision,
        None
    );
    assert_eq!(
        names_since_the_last_start(&living.stage),
        [
            "daemon_started",
            "unaccepted_files_decided",
            "settings_changed"
        ]
    );
    let decided = &living.events_named("unaccepted_files_decided")[0];
    assert_eq!(
        decided.occurrence.kind,
        EventKind::UnacceptedFilesDecided {
            choice: Some(ChoiceAboutFiles::Accept),
            revision_before: None,
            revision_after: living.stage.stage.data_revision(),
            rejected: None,
        }
    );
    assert_eq!(living.stage.body_text(decided), first.output.unwrap());
}

#[tokio::test]
async fn answer_without_a_project_outlives_a_kill_right_after_it() {
    let prepared = StageWithoutAProject::with_a_template();
    let daemon = prepared.start();
    let mut client = prepared.client().await;
    let mark_before_the_answer = prepared.mark();
    accept_the_changed_files(&mut client).await;
    daemon.stop_with(Signal::KILL);

    let _daemon = prepared.start();
    let mut client = prepared.client().await;

    assert_eq!(mark_before_the_answer, None);
    assert_eq!(question_about_the_files(&mut client).await, None);
    assert_eq!(prepared.stage.uncommitted_changes_of_data(), "");
    assert_eq!(
        prepared.mark().unwrap().lines().nth(1).unwrap(),
        prepared.stage.data_revision()
    );
}

#[tokio::test]
async fn empty_installation_is_accepted_silently() {
    let empty = StageWithoutAProject::without_a_shared_config();

    let _daemon = empty.start();
    let mut client = empty.client().await;
    let repository = empty.stage.repository("web-repository");
    let question = question_about_the_files(&mut client).await;
    let mark = empty.mark().unwrap();
    soon(client.add_project(PROJECT, &repository))
        .await
        .unwrap();

    assert_eq!(question, None);
    assert_eq!(mark.lines().last(), Some("none"));
    assert_eq!(question_about_the_files(&mut client).await, None);
}

#[tokio::test]
async fn rules_of_git_that_arteld_did_not_write_are_asked_about() {
    let empty = StageWithoutAProject::without_a_shared_config();
    write(
        &empty.data_directory.join(".gitignore"),
        "/run/\n/workflows/\n",
    );

    let _daemon = empty.start();
    let question = asked(&mut empty.client().await).await;

    assert!(
        question
            .question
            .starts_with(&asked_without_a_record(&empty.data_directory)),
        "{}",
        question.question
    );
    assert_eq!(
        question.output.unwrap(),
        "added .gitignore\n.gitignore\n@@ -0,0 +1,2 @@\n+/run/\n+/workflows/"
    );
    assert_eq!(empty.mark(), None);
}

#[tokio::test]
async fn question_is_closed_when_everything_it_asked_about_is_gone() {
    let installed = StageWithoutAProject::without_a_shared_config();
    let repository = installed.stage.repository("web-repository");
    write(
        &installed.stage.shared_config_file(),
        &format!("[projects.{PROJECT}]\npath = {repository:?}\n"),
    );
    let daemon = installed.start();
    asked(&mut installed.client().await).await;
    daemon.stop();

    fs::remove_file(installed.stage.shared_config_file()).unwrap();
    let _daemon = installed.start();
    let mut client = installed.client().await;

    assert_eq!(question_about_the_files(&mut client).await, None);
    let events = DaemonStage::events_kept_in(&installed.data_directory, PROJECT);
    let decided = events_named(&events, "unaccepted_files_decided");
    assert!(matches!(
        decided[..],
        [Event {
            occurrence: Occurrence {
                kind: EventKind::UnacceptedFilesDecided {
                    choice: None,
                    revision_before: None,
                    ..
                },
                ..
            },
            ..
        }]
    ));
}

#[tokio::test]
async fn arteld_that_did_not_mark_the_accepted_is_followed_without_a_question() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.stop_daemon();
    let mark = living.stage.stage.file_with_the_mark();
    fs::remove_file(&mark).unwrap();

    let mut client = living.started_again().await;
    let question_after_the_update = question_about_the_files(&mut client).await;
    created_task(&mut client, "feature").await;
    living.stage.events_with(2, "turn_started");
    living.stage.kill_daemon();
    fs::remove_file(&mark).unwrap();
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    let mut client = living.started_again().await;
    let question_about_the_edit = asked(&mut client).await;
    answer_about_the_files(&mut client, "revert").await.unwrap();

    assert_eq!(question_after_the_update, None);
    assert_eq!(options_of(&question_about_the_edit), ["accept", "revert"]);
    assert_eq!(living.text(CONFIG_OF_THE_PROJECT), None);
}

#[tokio::test]
async fn arteld_that_did_not_describe_the_accepted_is_followed_by_one_question() {
    let stage = DaemonStage::where_nobody_accepted_the_settings(env!("CARGO_BIN_EXE_arteld"));
    let repository = stage.repository("web-repository");
    stage.write_shared_config(&format!("[projects.{PROJECT}]\npath = {repository:?}\n"));
    let mut journal = stage.begin_journal_of(PROJECT);
    for kind in [
        EventKind::DaemonStarted { keeps_ledger: true },
        EventKind::SettingsChanged {
            shared_config_sha256: None,
            accepted_files_sha256: None,
        },
        EventKind::DaemonStopped,
    ] {
        journal
            .append(Occurrence {
                time: Timestamp::now(),
                ..about_the_project(kind)
            })
            .unwrap();
    }
    drop(journal);

    let daemon = stage.start_daemon();
    let mut client = client_of(&stage.data_directory()).await;
    let question = asked(&mut client).await;
    accept_the_changed_files(&mut client).await;
    daemon.stop_with(Signal::KILL);
    let _daemon = stage.start_daemon();
    let mut client = client_of(&stage.data_directory()).await;

    assert_shown_whole(
        &question,
        &stage.data_directory(),
        &files_with_settings(&stage, &stage.data_directory(), &[".gitignore"]),
    );
    assert_eq!(soon(client.list_attention()).await.unwrap(), []);
}
