#![allow(dead_code)]

use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;

use artel_proto::{
    AttentionReason, AttentionSubject, Event, EventKind, ListedAttention, Occurrence,
    OperatorClient, TaskAddress,
};

use crate::task_client::{client_with_the_project, created_task, soon};
use crate::task_stage::{PROJECT, TaskStage};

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

    pub fn last_file_of_the_journal(&self, extension: &str) -> PathBuf {
        fs::read_dir(self.project_directory().join("journal"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|file| file.extension().is_some_and(|found| found == extension))
            .max()
            .unwrap()
    }

    pub fn name_of_the_day_file(&self) -> String {
        self.last_file_of_the_journal("jsonl")
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned()
    }

    pub fn write_into_the_last_file(&self, extension: &str, written: &str) {
        write!(
            File::options()
                .append(true)
                .open(self.last_file_of_the_journal(extension))
                .unwrap(),
            "{written}"
        )
        .unwrap();
    }

    pub fn approval_nobody_gave(&self) -> String {
        self.event_nobody_recorded(1, EventKind::StepApproved)
    }

    pub fn event_nobody_recorded(&self, place_after_the_last: u64, kind: EventKind) -> String {
        let last_event = self.stage.events().pop().unwrap();
        let event = Event::new(
            last_event.sequence_number + place_after_the_last,
            PROJECT,
            Occurrence {
                task: Some(self.task.task),
                step: Some("implement".to_owned()),
                ..Occurrence::new(last_event.occurrence.time, kind)
            },
            None,
        );
        serde_json::to_string(&event).unwrap()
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
