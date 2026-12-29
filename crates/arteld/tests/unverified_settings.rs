mod daemon_stage;
mod forged_lines;
mod journal_stage;
mod living_agent;
mod task_client;
mod task_stage;

use std::fs;

use artel_core::data_directory::{AcceptedFiles, DataDirectory};
use artel_core::settings::SharedConfig;
use artel_proto::{
    AttentionSubject, EventKind, ListedAttention, Occurrence, OperatorClient,
    UnverifiedJournalReason,
};
use daemon_stage::{DaemonStage, write};
use forged_lines::{directory_of_the_journal, forge, remove_the_record_of_the_end};
use jiff::Timestamp;
use journal_stage::{accept_the_journal, items_about, the_journal};
use living_agent::{
    AGENT_AT_WORK, CONFIG_OF_THE_PROJECT, LONGER_GATE, StageWithALivingAgent, TEMPLATE, asked,
    options_of,
};
use task_client::{
    accept_the_changed_files, answer_about_the_files, client_after_a_restart, created_task,
    question_about_the_files, soon,
};
use task_stage::{PROJECT, SCRIPTED_AGENT, TaskStage, events_named, names_of, wait_until};

const NEIGHBOUR: &str = "docs";
const SOMEBODY_HIDDEN: &str = "somebody the unverified journal of project `web` may hide";
const COMMAND_AT_WORK: &str = "a command of the project in task web/1";
const NOTHING_IS_RECORDED: &str = "arteld cannot tell what changed in the files with settings: \
                                   the journal does not tell which files were accepted. ";
const PLANTED_BORDER: EventKind = EventKind::UnverifiedJournalFound {
    reason: UnverifiedJournalReason::RecordMissing,
    lines: 1,
};

impl StageWithALivingAgent {
    async fn with_a_question_about_the_journal() -> (Self, OperatorClient) {
        let (mut living, _client) = Self::between_its_turns().await;
        living.stage.kill_daemon();
        remove_the_record_of_the_end(&living.stage);
        let client = living.started_again().await;
        (living, client)
    }

    fn occurrence_of(&self, kind: EventKind) -> Occurrence {
        Occurrence {
            config_revision: Some(self.stage.stage.data_revision()),
            ..Occurrence::new(Timestamp::now(), kind)
        }
    }

    fn acceptance_of_the_files_on_the_disk(&self) -> Occurrence {
        let data_directory = DataDirectory::at(self.stage.stage.data_directory());
        let accepted_files = AcceptedFiles::taken_from_the_disk(&data_directory).unwrap();
        self.occurrence_of(EventKind::SettingsChanged {
            shared_config_sha256: SharedConfig::on_the_disk(&self.stage.stage.config_directory())
                .sha256(),
            accepted_files_sha256: Some(accepted_files.sha256()),
        })
    }

    async fn question_after_an_edit_hidden_by(
        &mut self,
        forged: impl IntoIterator<Item = EventKind>,
    ) -> ListedAttention {
        self.stage.kill_daemon();
        self.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
        let forged: Vec<Occurrence> = forged
            .into_iter()
            .map(|kind| self.occurrence_of(kind))
            .collect();
        forge(&self.stage, forged);
        let mut client = self.started_again().await;
        asked(&mut client).await
    }

    async fn started_again(&mut self) -> OperatorClient {
        self.stage.start_daemon_again();
        client_after_a_restart(&self.stage).await
    }

    fn names_since_the_last_start(&self) -> Vec<String> {
        names_of(&self.stage.events_since_the_last_start_of_the_daemon())
    }
}

async fn stage_with_a_neighbour() -> StageWithALivingAgent {
    let (living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let repository = living.stage.stage.repository("docs-repository");
    soon(client.add_project(NEIGHBOUR, &repository))
        .await
        .unwrap();
    living
}

fn assert_asked_about_the_edit_made_beside(question: &ListedAttention, at_work: &[&str]) {
    let expected_start = format!(
        "Files with settings changed while processes of artel worked: {}. ",
        at_work.join(", ")
    );
    assert!(
        question.question.starts_with(&expected_start),
        "{}",
        question.question
    );
    assert_eq!(options_of(question), ["accept", "revert"]);
    assert!(
        question
            .output
            .as_ref()
            .unwrap()
            .starts_with(&format!("added {CONFIG_OF_THE_PROJECT}\n")),
        "{question:#?}"
    );
}

fn assert_can_only_be_accepted(question: &ListedAttention) {
    assert!(
        question.question.starts_with(NOTHING_IS_RECORDED),
        "{}",
        question.question
    );
    assert_eq!(options_of(question), ["accept"]);
}

#[tokio::test]
async fn forged_stop_does_not_hide_the_edit_of_an_agent() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;

    let question = living
        .question_after_an_edit_hidden_by([EventKind::DaemonStopped])
        .await;

    assert_asked_about_the_edit_made_beside(
        &question,
        &[COMMAND_AT_WORK, AGENT_AT_WORK, SOMEBODY_HIDDEN],
    );
    assert_eq!(
        living.names_since_the_last_start(),
        [
            "daemon_started",
            "unaccepted_files_found",
            "settings_changed"
        ]
    );
}

#[tokio::test]
async fn forged_start_does_not_hide_the_edit_of_an_agent() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;

    let question = living
        .question_after_an_edit_hidden_by([EventKind::DaemonStarted { keeps_ledger: true }])
        .await;

    assert_asked_about_the_edit_made_beside(&question, &[SOMEBODY_HIDDEN]);
}

#[tokio::test]
async fn forged_border_does_not_make_the_stop_after_it_a_clean_one() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;

    let question = living
        .question_after_an_edit_hidden_by([PLANTED_BORDER, EventKind::DaemonStopped])
        .await;

    assert_asked_about_the_edit_made_beside(
        &question,
        &[COMMAND_AT_WORK, AGENT_AT_WORK, SOMEBODY_HIDDEN],
    );
}

#[tokio::test]
async fn forged_answer_does_not_close_the_question_about_the_files() {
    let (mut living, mut client) = StageWithALivingAgent::between_its_turns().await;
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    asked(&mut client).await;
    let revision = living.stage.stage.data_revision();

    let question = living
        .question_after_an_edit_hidden_by([
            EventKind::UnacceptedFilesDecided {
                choice: None,
                revision_before: revision.clone(),
                revision_after: revision,
                rejected: None,
            },
            EventKind::DaemonStopped,
        ])
        .await;

    assert_asked_about_the_edit_made_beside(
        &question,
        &[COMMAND_AT_WORK, AGENT_AT_WORK, SOMEBODY_HIDDEN],
    );
}

#[tokio::test]
async fn open_question_of_an_unverified_journal_still_names_who_worked() {
    let (mut living, mut client) = StageWithALivingAgent::between_its_turns().await;
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    asked(&mut client).await;
    living.stage.stop_daemon();
    let _client = living.started_again().await;

    let question = living.question_after_an_edit_hidden_by([]).await;

    assert_asked_about_the_edit_made_beside(&question, &[AGENT_AT_WORK, SOMEBODY_HIDDEN]);
}

#[tokio::test]
async fn forged_name_of_an_agent_is_shown_with_its_control_characters() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.kill_daemon();
    let started_agent = events_named(&living.stage.events(), "agent_started")[0]
        .occurrence
        .clone();
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    forge(
        &living.stage,
        [Occurrence {
            agent: Some("x\u{1b}[2J\nsettings".to_owned()),
            ..started_agent
        }],
    );

    let mut client = living.started_again().await;
    let question = asked(&mut client).await.question;

    assert!(
        question.contains("agent `x\\u{1b}[2J\\nsettings` of task web/1"),
        "{question}"
    );
}

#[tokio::test]
async fn kill_right_after_the_start_does_not_take_the_question_away() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.kill_daemon();
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    remove_the_record_of_the_end(&living.stage);
    let mut journal = living.stage.stage.open_journal_of(PROJECT);
    journal
        .append(living.occurrence_of(EventKind::DaemonStarted { keeps_ledger: true }))
        .unwrap();
    drop(journal);

    let mut client = living.started_again().await;
    let question = asked(&mut client).await;

    assert_eq!(living.events_named("unverified_journal_found").len(), 1);
    assert_asked_about_the_edit_made_beside(&question, &[SOMEBODY_HIDDEN]);
}

#[tokio::test]
async fn clean_stop_in_the_verified_journal_of_a_neighbour_is_enough() {
    let mut living = stage_with_a_neighbour().await;
    living.stage.stop_daemon();
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    remove_the_record_of_the_end(&living.stage);

    let mut client = living.started_again().await;

    assert_eq!(living.events_named("unverified_journal_found").len(), 1);
    assert_eq!(question_about_the_files(&mut client).await, None);
    assert_eq!(
        living.names_since_the_last_start(),
        ["daemon_started", "settings_changed"]
    );
    assert_eq!(living.stage.stage.uncommitted_changes_of_data(), "");
}

#[tokio::test]
async fn settings_nobody_changed_are_recorded_anew_without_a_question() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    let revision = living.stage.stage.data_revision();
    living.stage.kill_daemon();
    remove_the_record_of_the_end(&living.stage);

    let mut client = living.started_again().await;

    assert_eq!(question_about_the_files(&mut client).await, None);
    assert_eq!(
        living.names_since_the_last_start(),
        ["daemon_started", "settings_changed"]
    );
    assert_eq!(living.stage.stage.data_revision(), revision);
    let recorded = living.events_named("settings_changed").pop().unwrap();
    assert!(matches!(
        recorded.occurrence.kind,
        EventKind::SettingsChanged {
            shared_config_sha256: Some(_),
            accepted_files_sha256: Some(_)
        }
    ));
}

#[tokio::test]
async fn forged_records_without_fingerprints_do_not_hide_what_was_accepted() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;

    let question = living
        .question_after_an_edit_hidden_by([
            EventKind::SettingsChanged {
                shared_config_sha256: None,
                accepted_files_sha256: None,
            },
            EventKind::DaemonStarted {
                keeps_ledger: false,
            },
        ])
        .await;
    let mut client = client_after_a_restart(&living.stage).await;
    answer_about_the_files(&mut client, "revert").await.unwrap();

    assert_asked_about_the_edit_made_beside(&question, &[SOMEBODY_HIDDEN]);
    assert_eq!(living.text(CONFIG_OF_THE_PROJECT), None);
}

#[tokio::test]
async fn verified_journal_of_a_neighbour_is_stronger_than_a_line_from_the_future() {
    let mut living = stage_with_a_neighbour().await;
    living.stage.kill_daemon();
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    let in_the_future = "2099-01-01T00:00:00Z".parse().unwrap();
    let forged = [
        living.acceptance_of_the_files_on_the_disk(),
        living.occurrence_of(EventKind::DaemonStopped),
    ];
    forge(
        &living.stage,
        forged.map(|occurrence| Occurrence {
            time: in_the_future,
            ..occurrence
        }),
    );

    let mut client = living.started_again().await;

    assert_asked_about_the_edit_made_beside(
        &asked(&mut client).await,
        &[COMMAND_AT_WORK, AGENT_AT_WORK, SOMEBODY_HIDDEN],
    );
}

#[tokio::test]
async fn edit_beside_an_open_question_about_the_journal_is_noticed_and_waits() {
    let (living, mut client) = StageWithALivingAgent::with_a_question_about_the_journal().await;

    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    wait_until("arteld to notice the edit without a command", || {
        !living.events_named("unaccepted_files_found").is_empty()
    });
    let question = asked(&mut client).await;
    answer_about_the_files(&mut client, "revert").await.unwrap();

    assert_asked_about_the_edit_made_beside(&question, &[SOMEBODY_HIDDEN]);
    assert_eq!(living.text(CONFIG_OF_THE_PROJECT), None);
}

#[tokio::test]
async fn edit_made_while_arteld_was_down_waits_as_long_as_the_question_about_the_journal() {
    for take_down in [
        |stage: &mut TaskStage| stage.kill_daemon(),
        |stage: &mut TaskStage| {
            stage.stop_daemon();
        },
    ] {
        let (mut living, _client) =
            StageWithALivingAgent::with_a_question_about_the_journal().await;

        take_down(&mut living.stage);
        living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
        let mut client = living.started_again().await;

        assert_asked_about_the_edit_made_beside(&asked(&mut client).await, &[SOMEBODY_HIDDEN]);
    }
}

#[tokio::test]
async fn clean_stop_beside_an_open_question_about_the_journal_leaves_only_the_hidden() {
    let mut living = stage_with_a_neighbour().await;
    living.stage.kill_daemon();
    remove_the_record_of_the_end(&living.stage);
    let mut client = living.started_again().await;
    soon(client.create_task(NEIGHBOUR, "feature", "Describe the cursor", None))
        .await
        .unwrap();
    wait_until("the agent of the neighbour to start", || {
        !events_named(&living.stage.stage.events_of(NEIGHBOUR), "agent_started").is_empty()
    });

    living.stage.stop_daemon();
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    let mut client = living.started_again().await;

    assert_asked_about_the_edit_made_beside(&asked(&mut client).await, &[SOMEBODY_HIDDEN]);
}

#[tokio::test]
async fn edit_made_after_the_answer_about_the_journal_needs_no_question() {
    let (mut living, mut client) = StageWithALivingAgent::with_a_question_about_the_journal().await;
    accept_the_journal(&mut client).await;

    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    let beside_a_running_arteld = question_about_the_files(&mut client).await;
    living.stage.stop_daemon();
    living.write(CONFIG_OF_THE_PROJECT, "[gate]\ntimeout = \"6m\"\n");
    let mut client = living.started_again().await;

    assert_eq!(beside_a_running_arteld, None);
    assert_eq!(question_about_the_files(&mut client).await, None);
    assert_eq!(living.stage.stage.uncommitted_changes_of_data(), "");
}

#[tokio::test]
async fn journal_of_a_project_left_out_of_the_config_holds_no_edit() {
    let (mut living, mut client) = StageWithALivingAgent::with_a_question_about_the_journal().await;
    let config = living.stage.stage.shared_config();
    let (config_without_the_project, _) = config.split_once("[projects.web]").unwrap();
    write(
        &living.stage.stage.shared_config_file(),
        config_without_the_project,
    );
    let question = asked(&mut client).await;
    accept_the_changed_files(&mut client).await;
    let projects = soon(client.list_projects()).await.unwrap();

    living.write(TEMPLATE, "# without steps\n");
    let beside_a_running_arteld = question_about_the_files(&mut client).await;
    living.stage.stop_daemon();
    living.write(TEMPLATE, "# still without steps\n");
    let mut client = living.started_again().await;

    assert!(
        question.question.contains(SOMEBODY_HIDDEN),
        "{}",
        question.question
    );
    assert!(projects.is_empty());
    assert_eq!(beside_a_running_arteld, None);
    assert_eq!(question_about_the_files(&mut client).await, None);
}

#[tokio::test]
async fn first_start_with_projects_in_the_config_accepts_the_settings() {
    let stage = DaemonStage::new(env!("CARGO_BIN_EXE_arteld"));
    let repository = stage.repository("web-repository");
    stage.write_shared_config(&format!("[projects.{PROJECT}]\npath = {repository:?}\n"));
    stage.write_into_data_directory(CONFIG_OF_THE_PROJECT, LONGER_GATE);

    let _daemon = stage.start_daemon();
    let mut client = soon(OperatorClient::connect(&stage.operator_socket()))
        .await
        .unwrap();

    assert_eq!(question_about_the_files(&mut client).await, None);
    assert_eq!(items_about(&mut client, &the_journal()).await.len(), 1);
    assert_eq!(
        names_of(&stage.events_of(PROJECT)),
        [
            "unverified_journal_found",
            "daemon_started",
            "settings_changed"
        ]
    );
    assert_eq!(stage.uncommitted_changes_of_data(), "");
}

#[tokio::test]
async fn removed_journal_of_the_only_project_leaves_the_files_to_be_accepted() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.kill_daemon();
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    fs::remove_dir_all(directory_of_the_journal(&living.stage, PROJECT)).unwrap();

    let mut client = living.started_again().await;
    let question = asked(&mut client).await;

    assert_can_only_be_accepted(&question);
    accept_the_changed_files(&mut client).await;
    assert_eq!(question_about_the_files(&mut client).await, None);
    assert_eq!(
        living.names_since_the_last_start(),
        [
            "daemon_started",
            "unaccepted_files_found",
            "unaccepted_files_decided",
            "settings_changed"
        ]
    );
}

#[tokio::test]
async fn removed_journal_is_noticed_beside_the_verified_one_of_a_neighbour() {
    let mut living = stage_with_a_neighbour().await;
    living.stage.kill_daemon();
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    fs::remove_dir_all(directory_of_the_journal(&living.stage, PROJECT)).unwrap();

    let mut client = living.started_again().await;

    assert_asked_about_the_edit_made_beside(&asked(&mut client).await, &[SOMEBODY_HIDDEN]);
}

#[tokio::test]
async fn files_accepted_after_a_loss_are_recorded_whole() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.kill_daemon();
    fs::remove_dir_all(living.stage.stage.data_directory().join(".git")).unwrap();
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    remove_the_record_of_the_end(&living.stage);
    let mut client = living.started_again().await;
    let question = asked(&mut client).await;
    accept_the_changed_files(&mut client).await;

    living.stage.kill_daemon();
    remove_the_record_of_the_end(&living.stage);
    let mut client = living.started_again().await;

    assert_eq!(options_of(&question), ["accept"]);
    assert_eq!(question_about_the_files(&mut client).await, None);
}

#[tokio::test]
async fn edit_made_after_the_journal_was_accepted_can_be_reverted() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.kill_daemon();
    remove_the_record_of_the_end(&living.stage);
    let mut client = living.started_again().await;
    accept_the_journal(&mut client).await;
    created_task(&mut client, "feature").await;
    living.stage.events_with(2, "turn_started");

    living.stage.kill_daemon();
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    let mut client = living.started_again().await;
    let question = asked(&mut client).await;

    assert!(
        question
            .question
            .contains(&format!("agent `{SCRIPTED_AGENT}` of task web/2")),
        "{}",
        question.question
    );
    assert!(!question.question.contains(SOMEBODY_HIDDEN));
    assert_eq!(options_of(&question), ["accept", "revert"]);
    answer_about_the_files(&mut client, "revert").await.unwrap();
    assert_eq!(living.text(CONFIG_OF_THE_PROJECT), None);
}

#[tokio::test]
async fn data_directory_moved_by_hand_goes_on_after_both_questions_are_accepted() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.kill_daemon();
    let stage = &living.stage.stage;
    let moved_data = stage.root().join("moved-data");
    let config = stage.shared_config().replacen(
        &format!("data_dir = {:?}", stage.data_directory()),
        &format!("data_dir = {moved_data:?}"),
        1,
    );
    fs::rename(stage.data_directory(), &moved_data).unwrap();
    write(&stage.shared_config_file(), &config);
    stage.forget_the_daemon_record();

    let _daemon = stage.start_daemon_with_data_in(&moved_data);
    let mut client = soon(OperatorClient::connect(
        &DataDirectory::at(&moved_data).operator_socket(),
    ))
    .await
    .unwrap();
    let question = asked(&mut client).await;
    accept_the_changed_files(&mut client).await;
    accept_the_journal(&mut client).await;
    let created = created_task(&mut client, "feature").await;

    assert_eq!(options_of(&question), ["accept", "revert"]);
    assert!(
        question
            .output
            .unwrap()
            .starts_with(&format!("changed {}\n", living.name_of_the_shared_config()))
    );
    assert_eq!(living.stage.stage.shared_config(), config);
    assert_eq!(created.task.to_string(), "2");
    assert!(
        items_about(&mut client, &AttentionSubject::Settings)
            .await
            .is_empty()
    );
}
