#![allow(dead_code)]

use std::fmt::Debug;
use std::future::Future;

use artel_proto::{ClientError, ListedAttention, ListedTask, OperatorClient, TaskAddress};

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

pub fn refusal_of<Answer: Debug>(answer: Result<Answer, ClientError>) -> String {
    match answer {
        Err(ClientError::Refused { message }) => message,
        other_answer => panic!("the daemon was expected to refuse, it gave {other_answer:?}"),
    }
}

pub fn step_of(task: &ListedTask) -> Option<&str> {
    task.step.as_deref()
}
