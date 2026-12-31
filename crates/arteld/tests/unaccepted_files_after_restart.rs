mod daemon_stage;
mod living_agent;
mod task_client;
mod task_stage;

use std::fs;
use std::path::PathBuf;

use artel_proto::{AnsweredAttention, ChoiceAboutFiles, EventKind, OperatorClient};
use daemon_stage::{Place, write};
use living_agent::{
    AGENT_AT_WORK, CONFIG_OF_THE_PROJECT, LONGER_GATE, PLAN_WITH_A_SERVER, StageWithALivingAgent,
    TEMPLATE, asked, asked_without_a_record, options_of,
};
use rustix::process::{Pid, Signal, kill_process};
use task_client::{
    accept_the_changed_files, answer_about_the_files, client_after_a_restart,
    client_with_the_project, created_task, question_about_the_files, refusal_of, soon,
};
use task_stage::{PROJECT, TASK_TITLE, TaskStage, names_of, process_is_alive, wait_until};

const WAITS_FOR_THE_ANSWER: &str = "project `web` starts no new work until you answer about the \
     changed files with settings: look at them with `artel attention list`";

const MARK_OF_A_LEDGER: &str = ",\"keeps_ledger\":true";

fn names_since_the_last_start(stage: &TaskStage) -> Vec<String> {
    names_of(&stage.events_since_the_last_start_of_the_daemon())
}

async fn started_again(stage: &mut TaskStage) -> OperatorClient {
    stage.start_daemon_again();
    client_after_a_restart(stage).await
}

async fn refusal_of_a_new_task(client: &mut OperatorClient) -> String {
    refusal_of(soon(client.create_task(PROJECT, "feature", TASK_TITLE, None)).await)
}

fn journal_directory_of(stage: &TaskStage, project: &str) -> PathBuf {
    stage
        .stage
        .data_directory()
        .join("projects")
        .join(project)
        .join("journal")
}

fn leave_the_journal_of_an_arteld_without_a_ledger(stage: &TaskStage) {
    stage.stage.forget_the_daemon_record();
    for entry in fs::read_dir(journal_directory_of(stage, PROJECT)).unwrap() {
        let file = entry.unwrap().path();
        if file
            .extension()
            .is_some_and(|extension| extension == "ledger")
        {
            fs::remove_file(file).unwrap();
            continue;
        }
        let lines: String = fs::read_to_string(&file)
            .unwrap()
            .lines()
            .map(|line| {
                let without_the_mark = line.replace(MARK_OF_A_LEDGER, "");
                let mut event: serde_json::Value = serde_json::from_str(&without_the_mark).unwrap();
                event
                    .as_object_mut()
                    .unwrap()
                    .remove("accepted_files_sha256");
                format!("{event}\n")
            })
            .collect();
        fs::write(file, lines).unwrap();
    }
}

#[tokio::test]
async fn edit_made_after_a_clean_stop_is_accepted_although_an_agent_had_worked() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.stop_daemon();
    let last_before_the_start = names_of(&living.stage.events()).pop().unwrap();

    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    let mut client = started_again(&mut living.stage).await;

    assert_eq!(last_before_the_start, "daemon_stopped");
    assert_eq!(question_about_the_files(&mut client).await, None);
    assert_eq!(
        names_since_the_last_start(&living.stage)[..2],
        ["daemon_started", "settings_changed"]
    );
    assert_eq!(living.stage.stage.uncommitted_changes_of_data(), "");
    assert_eq!(living.events_named("unaccepted_files_found").len(), 0);
}

#[tokio::test]
async fn edit_found_after_a_kill_beside_an_agent_has_no_force_until_the_human_accepts_it() {
    let _place = Place::on_its_own();
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    let revision_before = living.stage.stage.data_revision();
    living.stage.kill_daemon();

    living.write(TEMPLATE, "name = \"feature\"\n");
    let mut client = started_again(&mut living.stage).await;
    let revision_while_the_question_is_open = living.stage.stage.data_revision();
    let question = asked(&mut client).await;
    let refusal = refusal_of_a_new_task(&mut client).await;
    accept_the_changed_files(&mut client).await;

    assert_eq!(revision_while_the_question_is_open, revision_before);
    assert!(
        question.question.starts_with(&format!(
            "Files with settings changed while processes of artel worked: \
             a command of the project in task web/1, {AGENT_AT_WORK}. "
        )),
        "{}",
        question.question
    );
    assert_eq!(options_of(&question), ["accept", "revert"]);
    assert!(
        question
            .output
            .unwrap()
            .starts_with(&format!("changed {TEMPLATE}\n"))
    );
    assert_eq!(refusal, WAITS_FOR_THE_ANSWER);
    assert_eq!(
        names_since_the_last_start(&living.stage),
        [
            "daemon_started",
            "unaccepted_files_found",
            "unaccepted_files_decided",
            "settings_changed",
        ]
    );
    assert_ne!(living.stage.stage.data_revision(), revision_before);
}

#[tokio::test]
async fn edit_committed_beside_an_agent_is_found_after_a_kill() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.kill_daemon();

    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    let data_directory = living.stage.stage.data_directory();
    daemon_stage::git(&data_directory, &["add", "--all"]);
    daemon_stage::git(
        &data_directory,
        &[
            "commit",
            "--quiet",
            "--message",
            "Record configuration changes",
        ],
    );
    let mut client = started_again(&mut living.stage).await;
    let question = asked(&mut client).await;
    answer_about_the_files(&mut client, "revert").await.unwrap();

    assert!(
        question
            .output
            .unwrap()
            .starts_with(&format!("added {CONFIG_OF_THE_PROJECT}\n"))
    );
    assert_eq!(living.text(CONFIG_OF_THE_PROJECT), None);
}

#[tokio::test]
async fn edit_found_after_a_kill_is_accepted_when_arteld_had_started_nobody() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let mut stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "single_turn");
    client_with_the_project(&stage).await;
    stage.kill_daemon();

    stage.write_project_config(LONGER_GATE);
    let mut client = started_again(&mut stage).await;

    assert_eq!(question_about_the_files(&mut client).await, None);
    assert_eq!(
        names_since_the_last_start(&stage),
        ["daemon_started", "settings_changed"]
    );
}

#[tokio::test]
async fn edit_beside_the_journal_of_an_arteld_without_a_ledger_can_only_be_accepted() {
    let _place = Place::on_its_own();
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.kill_daemon();
    leave_the_journal_of_an_arteld_without_a_ledger(&living.stage);

    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    let mut client = started_again(&mut living.stage).await;
    let question = asked(&mut client).await;
    accept_the_changed_files(&mut client).await;

    assert!(
        question.question.starts_with(&asked_without_a_record(
            &living.stage.stage.data_directory()
        )),
        "{}",
        question.question
    );
    assert_eq!(options_of(&question), ["accept"]);
    assert_eq!(question_about_the_files(&mut client).await, None);
    assert_eq!(
        names_since_the_last_start(&living.stage)[..4],
        [
            "daemon_started",
            "unaccepted_files_found",
            "unaccepted_files_decided",
            "settings_changed",
        ]
    );
}

#[tokio::test]
async fn open_question_outlives_a_clean_restart_and_is_recorded_once() {
    let (mut living, mut client) = StageWithALivingAgent::between_its_turns().await;
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    let before_the_restart = asked(&mut client).await;

    living.stage.stop_daemon();
    let mut client = started_again(&mut living.stage).await;
    let refused_before_it_is_shown =
        refusal_of(answer_without_looking(&mut client, before_the_restart.number).await);
    let after_the_restart = asked(&mut client).await;
    let refusal = refusal_of_a_new_task(&mut client).await;
    let answered = answer_about_the_files(&mut client, "revert").await.unwrap();

    assert_eq!(after_the_restart, before_the_restart);
    assert!(
        refused_before_it_is_shown.contains("was not shown"),
        "{refused_before_it_is_shown}"
    );
    assert_eq!(refusal, WAITS_FOR_THE_ANSWER);
    assert!(matches!(
        answered,
        AnsweredAttention::WithRejectedFiles { .. }
    ));
    assert_eq!(living.text(CONFIG_OF_THE_PROJECT), None);
    assert_eq!(living.events_named("unaccepted_files_found").len(), 1);
}

async fn answer_without_looking(
    client: &mut OperatorClient,
    item: u64,
) -> Result<AnsweredAttention, artel_proto::ClientError> {
    soon(client.answer_attention(
        artel_proto::AttentionSubject::Settings,
        item,
        artel_proto::ChosenAnswer::Option("accept".to_owned()),
    ))
    .await
}

#[tokio::test]
async fn question_is_closed_at_the_start_when_the_files_came_back_meanwhile() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let (mut living, mut client) = StageWithALivingAgent::between_its_turns().await;
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    asked(&mut client).await;
    living.stage.stop_daemon();

    let config = living
        .stage
        .stage
        .data_directory()
        .join(CONFIG_OF_THE_PROJECT);
    fs::remove_file(config).unwrap();
    let mut client = started_again(&mut living.stage).await;

    assert_eq!(question_about_the_files(&mut client).await, None);
    assert_eq!(
        names_since_the_last_start(&living.stage)[..2],
        ["daemon_started", "unaccepted_files_decided"]
    );
    assert!(matches!(
        living.events_named("unaccepted_files_decided")[0]
            .occurrence
            .kind,
        EventKind::UnacceptedFilesDecided { choice: None, .. }
    ));
}

#[tokio::test]
async fn accepted_shared_config_is_put_back_after_a_restart() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    let accepted_config = living.stage.stage.shared_config();
    living.stage.kill_daemon();

    let config_without_projects = accepted_config
        .split("[projects.")
        .next()
        .unwrap()
        .to_owned();
    write(
        &living.stage.stage.shared_config_file(),
        &config_without_projects,
    );
    let mut client = started_again(&mut living.stage).await;
    let projects_while_the_question_is_open = soon(client.list_projects()).await.unwrap();
    let question = asked(&mut client).await;
    let repository = living.stage.stage.repository("docs-repository");
    let refusal = refusal_of(soon(client.add_project("docs", &repository)).await);
    answer_about_the_files(&mut client, "revert").await.unwrap();

    assert_eq!(projects_while_the_question_is_open.len(), 1);
    assert!(
        question
            .question
            .contains("Every project waits for the answer")
    );
    assert_eq!(
        refusal,
        "the shared config waits for your answer: look at it with `artel attention list`"
    );
    assert_eq!(living.stage.stage.shared_config(), accepted_config);
}

#[tokio::test]
async fn accepted_removal_of_the_last_project_is_not_asked_about_again() {
    let (mut living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let config = living.stage.stage.shared_config();
    write(
        &living.stage.stage.shared_config_file(),
        config.split("[projects.").next().unwrap(),
    );
    accept_the_changed_files(&mut client).await;

    living.stage.kill_daemon();
    let mut client = started_again(&mut living.stage).await;

    assert_eq!(question_about_the_files(&mut client).await, None);
    assert_eq!(soon(client.list_projects()).await.unwrap(), []);
}

#[tokio::test]
async fn files_whose_accepted_revision_git_lost_can_only_be_accepted() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.kill_daemon();
    let objects = living.stage.stage.data_directory().join(".git/objects");
    fs::remove_dir_all(&objects).unwrap();
    fs::create_dir(&objects).unwrap();

    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    let mut client = started_again(&mut living.stage).await;
    let question = asked(&mut client).await;
    let refused_revert = refusal_of(answer_about_the_files(&mut client, "revert").await);
    let refused_task = refusal_of_a_new_task(&mut client).await;
    accept_the_changed_files(&mut client).await;
    let question_after_the_answer = question_about_the_files(&mut client).await;

    assert!(
        question
            .question
            .starts_with("arteld cannot tell what changed in the files with settings: revision ")
            && question
                .question
                .contains("Every project waits for the answer"),
        "{}",
        question.question
    );
    assert_eq!(options_of(&question), ["accept"]);
    assert!(
        refused_revert.contains("has no option `revert`"),
        "{refused_revert}"
    );
    assert_eq!(refused_task, WAITS_FOR_THE_ANSWER);
    assert_eq!(question_after_the_answer, None);
    assert_eq!(living.stage.stage.uncommitted_changes_of_data(), "");
}

#[tokio::test]
async fn shared_config_whose_accepted_text_git_lost_can_only_be_accepted() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    living.stage.kill_daemon();
    daemon_stage::git(
        &living.stage.stage.data_directory(),
        &["update-ref", "-d", "refs/artel/shared-config"],
    );

    living.add_to_the_shared_config("# changed\n");
    let mut client = started_again(&mut living.stage).await;
    let question = asked(&mut client).await;
    let refused_task = refusal_of_a_new_task(&mut client).await;
    accept_the_changed_files(&mut client).await;
    living.stage.kill_daemon();
    let mut client = started_again(&mut living.stage).await;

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
    assert_eq!(refused_task, WAITS_FOR_THE_ANSWER);
    assert_eq!(question_about_the_files(&mut client).await, None);
}

#[tokio::test]
async fn journal_planted_beside_the_real_one_does_not_tell_what_was_accepted() {
    let (mut living, mut client) = StageWithALivingAgent::between_its_turns().await;
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    asked(&mut client).await;
    let revision = living.stage.stage.data_revision();
    let forged = format!(
        "{{\"v\":1,\"seq\":1,\"time\":\"2099-01-01T00:00:00Z\",\"project\":\"planted\",\
         \"config_rev\":\"{revision}\",\"type\":\"unaccepted_files_decided\",\"choice\":\"accept\",\
         \"revision_before\":\"{revision}\",\"revision_after\":\"{revision}\"}}\n\
         {{\"v\":1,\"seq\":2,\"time\":\"2099-01-01T00:00:00Z\",\"project\":\"planted\",\
         \"type\":\"daemon_stopped\"}}\n"
    );
    let planted = journal_directory_of(&living.stage, "planted");
    write(&planted.join("2099-01-01.jsonl"), &forged);

    living.stage.stop_daemon();
    let mut client = started_again(&mut living.stage).await;
    asked(&mut client).await;

    let put_aside = fs::read_to_string(planted.join("2099-01-01.foreign")).unwrap();
    for line in forged.lines() {
        assert!(put_aside.contains(line), "{put_aside}");
    }
}

#[tokio::test]
async fn stop_beside_a_process_that_goes_on_is_not_a_clean_one() {
    let mut stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "single_turn");
    stage.write_workflow("feature", PLAN_WITH_A_SERVER);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with(1, "gate_finished");
    let server: u32 = fs::read_to_string(stage.copy_directory().with_file_name("server.pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();

    stage.stop_daemon();
    let server_outlived_the_daemon = process_is_alive(server);
    let names_after_the_stop = names_of(&stage.events());
    stage.write_project_config(LONGER_GATE);
    let mut client = started_again(&mut stage).await;
    let question = asked(&mut client).await;
    let _already_gone = kill_process(
        Pid::from_raw(i32::try_from(server).unwrap()).unwrap(),
        Signal::KILL,
    );
    wait_until("the end of the server", || !process_is_alive(server));

    assert!(server_outlived_the_daemon);
    assert!(!names_after_the_stop.contains(&"daemon_stopped".to_owned()));
    assert!(
        question
            .question
            .contains("a command of the project in task web/1"),
        "{}",
        question.question
    );
}

#[tokio::test]
async fn revert_after_a_kill_keeps_the_rejected_files_in_git() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    let accepted_template = living.text(TEMPLATE).unwrap();
    living.stage.kill_daemon();
    living.write(TEMPLATE, "name = \"rejected\"\n");

    let mut client = started_again(&mut living.stage).await;
    let question = asked(&mut client).await;
    let answered = answer_about_the_files(&mut client, "revert").await.unwrap();

    let rejected = format!("refs/artel/rejected/{}", question.number);
    assert_eq!(
        answered,
        AnsweredAttention::WithRejectedFiles {
            rejected: rejected.clone()
        }
    );
    assert_eq!(living.text(TEMPLATE).unwrap(), accepted_template);
    assert_eq!(
        daemon_stage::git(
            &living.stage.stage.data_directory(),
            &["show", &format!("{rejected}:{TEMPLATE}")]
        ),
        "name = \"rejected\""
    );
    assert!(matches!(
        living.events_named("unaccepted_files_decided")[0]
            .occurrence
            .kind,
        EventKind::UnacceptedFilesDecided {
            choice: Some(ChoiceAboutFiles::Revert),
            ..
        }
    ));
}
