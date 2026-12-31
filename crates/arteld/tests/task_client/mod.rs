#![allow(dead_code)]

use std::fmt::Debug;
use std::future::Future;

use artel_proto::{
    AnsweredAttention, AttentionSubject, ChosenAnswer, ClientError, ListedAttention, ListedTask,
    OperatorClient, TaskAddress,
};

use crate::daemon_stage::LONGEST_WAIT;
use crate::task_stage::{PROJECT, TASK_TITLE, TaskStage};

pub async fn soon<Awaited>(awaited: impl Future<Output = Awaited>) -> Awaited {
    tokio::time::timeout(LONGEST_WAIT, awaited)
        .await
        .expect("the daemon did not answer in time")
}

pub async fn client_with_the_project(task_stage: &TaskStage) -> OperatorClient {
    let mut client = soon(OperatorClient::connect(&task_stage.stage.operator_socket()))
        .await
        .unwrap();
    soon(client.add_project(PROJECT, &task_stage.repository()))
        .await
        .unwrap();
    client
}

pub async fn client_after_a_restart(task_stage: &TaskStage) -> OperatorClient {
    soon(OperatorClient::connect(&task_stage.stage.operator_socket()))
        .await
        .unwrap()
}

pub async fn created_task(client: &mut OperatorClient, workflow: &str) -> TaskAddress {
    created_task_on(client, workflow, None).await
}

pub async fn created_task_on(
    client: &mut OperatorClient,
    workflow: &str,
    existing_branch: Option<&str>,
) -> TaskAddress {
    let created = soon(client.create_task(PROJECT, workflow, TASK_TITLE, existing_branch))
        .await
        .unwrap();
    TaskAddress {
        project: created.project,
        task: created.task,
    }
}

pub async fn only_attention_item(client: &mut OperatorClient) -> ListedAttention {
    let mut attention_items = soon(client.list_attention()).await.unwrap();
    assert_eq!(attention_items.len(), 1, "items: {attention_items:#?}");
    attention_items.remove(0)
}

pub async fn question_about_the_files(client: &mut OperatorClient) -> Option<ListedAttention> {
    soon(client.list_attention())
        .await
        .unwrap()
        .into_iter()
        .find(|item| item.subject == AttentionSubject::Settings)
}

pub async fn answer_about_the_files(
    client: &mut OperatorClient,
    option: &str,
) -> Result<AnsweredAttention, ClientError> {
    let question = question_about_the_files(client)
        .await
        .expect("arteld asks about the changed files");
    soon(client.answer_attention(
        AttentionSubject::Settings,
        question.number,
        ChosenAnswer::Option(option.to_owned()),
    ))
    .await
}

pub async fn question_about_the_processes(client: &mut OperatorClient) -> Option<ListedAttention> {
    soon(client.list_attention())
        .await
        .unwrap()
        .into_iter()
        .find(|item| item.subject == AttentionSubject::Processes)
}

pub async fn answer_about_the_processes(
    client: &mut OperatorClient,
    option: &str,
) -> Result<AnsweredAttention, ClientError> {
    let question = question_about_the_processes(client)
        .await
        .expect("arteld asks about the processes of an agent");
    soon(client.answer_attention(
        AttentionSubject::Processes,
        question.number,
        ChosenAnswer::Option(option.to_owned()),
    ))
    .await
}

pub async fn accept_the_changed_files(client: &mut OperatorClient) {
    assert_eq!(
        answer_about_the_files(client, "accept").await.unwrap(),
        AnsweredAttention::Recorded
    );
}

pub fn refusal_of<Answer: Debug>(answer: Result<Answer, ClientError>) -> String {
    match answer {
        Err(ClientError::Refused { message }) => message,
        other_answer => panic!("the daemon was expected to refuse, it gave {other_answer:?}"),
    }
}

pub fn task_of(answered: AnsweredAttention) -> ListedTask {
    match answered {
        AnsweredAttention::AboutATask(task) => task,
        other_answer => panic!("the answer was expected to be about a task: {other_answer:?}"),
    }
}

pub fn step_of(task: &ListedTask) -> Option<&str> {
    task.step.as_deref()
}
