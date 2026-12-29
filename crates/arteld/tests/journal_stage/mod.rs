#![allow(dead_code)]

use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;

use artel_proto::{
    AnsweredAttention, AttentionReason, AttentionSubject, ChosenAnswer, Event, EventKind,
    ListedAttention, Occurrence, OperatorClient, TaskAddress,
};
use jiff::Timestamp;

use crate::task_client::{client_after_a_restart, client_with_the_project, created_task, soon};
use crate::task_stage::{PROJECT, TaskStage, events_named};

pub const REFUSAL_OF_NEW_WORK: &str = "project `web` starts no new work until you answer about \
                                       its journal, which arteld cannot verify: look at it with \
                                       `artel attention list`";

const STEP_THE_HUMAN_APPROVES: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
approve = true
"#;

pub struct StageWithAnApproval {
    pub stage: TaskStage,
    pub task: TaskAddress,
}

impl StageWithAnApproval {
    pub async fn reached() -> (Self, OperatorClient) {
        let stage =
            TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "foreign-journal-lines");
        stage.write_workflow("feature", STEP_THE_HUMAN_APPROVES);
        let mut client = client_with_the_project(&stage).await;
        let task = created_task(&mut client, "feature").await;
        stage.events_with_attention(1, "no_ready_signal");
        soon(client.signal_ready(&task)).await.unwrap();
        stage.events_with_attention(1, "approval");
        (Self { stage, task }, client)
    }

    pub fn project_directory(&self) -> PathBuf {
        self.stage
            .stage
            .data_directory()
            .join("projects")
            .join(PROJECT)
    }

    pub fn name_of_the_day_file(&self) -> String {
        last_file_of_the_journal(&self.stage, "jsonl")
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned()
    }

    pub fn approval_nobody_gave(&self) -> String {
        line_nobody_recorded(&self.stage, 1, about_the_step(EventKind::StepApproved))
    }

    pub fn write_into_the_last_file(&self, extension: &str, written: &str) {
        write_into_the_last_file_of_the_journal(&self.stage, extension, written);
    }

    pub async fn restarted(&mut self) -> OperatorClient {
        self.stage.stop_daemon();
        self.stage.start_daemon_again();
        client_after_a_restart(&self.stage).await
    }

    pub async fn killed_and_started_with_forged(&mut self, forged: &[EventKind]) -> OperatorClient {
        self.stage.kill_daemon();
        forge(&self.stage, forged.iter().cloned().map(about_the_step));
        self.stage.start_daemon_again();
        client_after_a_restart(&self.stage).await
    }

    pub fn end_of_the_last_step(&self) -> [EventKind; 2] {
        let events = self.stage.events();
        let ready_branch = events_named(&events, "branch_checked")
            .last()
            .unwrap()
            .occurrence
            .kind
            .clone();
        [EventKind::StepApproved, ready_branch]
    }

    pub async fn assert_the_step_still_waits_for_the_human(&self, client: &mut OperatorClient) {
        let shown = soon(client.show_task(&self.task)).await.unwrap();
        assert_eq!(shown.outcome, None);
        let waiting = items_about(client, &AttentionSubject::from(&self.task)).await;
        assert_eq!(
            waiting
                .iter()
                .map(|item| (item.reason, item.step.as_deref()))
                .collect::<Vec<_>>(),
            [(AttentionReason::Approval, Some("implement"))]
        );
    }
}

pub fn directory_of_the_journal(stage: &TaskStage, project: &str) -> PathBuf {
    stage
        .stage
        .data_directory()
        .join("projects")
        .join(project)
        .join("journal")
}

pub fn last_file_of_the_journal(stage: &TaskStage, extension: &str) -> PathBuf {
    fs::read_dir(directory_of_the_journal(stage, PROJECT))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|file| file.extension().is_some_and(|found| found == extension))
        .max()
        .unwrap()
}

pub fn write_into_the_last_file_of_the_journal(stage: &TaskStage, extension: &str, written: &str) {
    write!(
        File::options()
            .append(true)
            .open(last_file_of_the_journal(stage, extension))
            .unwrap(),
        "{written}"
    )
    .unwrap();
}

pub fn remove_the_ledger(stage: &TaskStage) {
    fs::remove_file(last_file_of_the_journal(stage, "ledger")).unwrap();
}

pub fn remove_the_record_of_the_end(stage: &TaskStage) {
    fs::remove_file(stage.stage.daemon_record().end_of_the_journal(PROJECT)).unwrap();
}

pub fn about_the_step(kind: EventKind) -> Occurrence {
    Occurrence {
        task: Some(1),
        step: Some("implement".to_owned()),
        ..about_the_project(kind)
    }
}

pub fn about_the_project(kind: EventKind) -> Occurrence {
    Occurrence::new(Timestamp::now(), kind)
}

pub fn line_nobody_recorded(
    stage: &TaskStage,
    place_after_the_last: u64,
    occurrence: Occurrence,
) -> String {
    let last_number = stage.events().last().unwrap().sequence_number;
    let event = Event::new(
        last_number + place_after_the_last,
        PROJECT,
        occurrence,
        None,
    );
    serde_json::to_string(&event).unwrap()
}

pub fn forge(stage: &TaskStage, forged: impl IntoIterator<Item = Occurrence>) {
    let lines: String = (1..)
        .zip(forged)
        .map(|(place, occurrence)| format!("{}\n", line_nobody_recorded(stage, place, occurrence)))
        .collect();
    write_into_the_last_file_of_the_journal(stage, "jsonl", &lines);
    remove_the_ledger(stage);
    remove_the_record_of_the_end(stage);
}

pub fn option(id: &str) -> ChosenAnswer {
    ChosenAnswer::Option(id.to_owned())
}

pub async fn accept_the_journal(client: &mut OperatorClient) -> u64 {
    let number = question_about_the_journal(client).await.number;
    let answered = soon(client.answer_attention(the_journal(), number, option("accept")))
        .await
        .unwrap();
    assert_eq!(answered, AnsweredAttention::Recorded);
    number
}

pub fn the_journal() -> AttentionSubject {
    AttentionSubject::Journal {
        project: PROJECT.to_owned(),
    }
}

pub async fn items_about(
    client: &mut OperatorClient,
    subject: &AttentionSubject,
) -> Vec<ListedAttention> {
    let mut items = soon(client.list_attention()).await.unwrap();
    items.retain(|item| &item.subject == subject);
    items
}

pub async fn question_about_the_journal(client: &mut OperatorClient) -> ListedAttention {
    let mut questions = items_about(client, &the_journal()).await;
    assert_eq!(questions.len(), 1, "questions: {questions:#?}");
    questions.remove(0)
}
