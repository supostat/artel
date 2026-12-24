use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::{
    AttentionAnswer, EventsSubscribe, Hello, ProjectAdd, ResponseError, ReviewRemark, TaskAddress,
    TaskCreate, TaskList, TaskRestore,
};

pub const PROTOCOL_VERSION: u32 = 1;

const HELLO: &str = "hello";
const PROJECT_ADD: &str = "project.add";
const PROJECT_LIST: &str = "project.list";
const AGENT_LIST: &str = "agent.list";
const EVENTS_SUBSCRIBE: &str = "events.subscribe";
const TASK_CREATE: &str = "task.create";
const TASK_LIST: &str = "task.list";
const TASK_SHOW: &str = "task.show";
const TASK_STOP: &str = "task.stop";
const TASK_ABANDON: &str = "task.abandon";
const TASK_SIGNAL_READY: &str = "task.signal_ready";
const TASK_RESTORE: &str = "task.restore";
const ATTENTION_LIST: &str = "attention.list";
const ATTENTION_ANSWER: &str = "attention.answer";
const REVIEW_REMARK: &str = "review.remark";
const REVIEW_APPROVE: &str = "review.approve";
const REVIEW_REJECT: &str = "review.reject";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Operation {
    Hello(Hello),
    ProjectAdd(ProjectAdd),
    ProjectList,
    AgentList,
    EventsSubscribe(EventsSubscribe),
    TaskCreate(TaskCreate),
    TaskList(TaskList),
    TaskShow(TaskAddress),
    TaskStop(TaskAddress),
    TaskAbandon(TaskAddress),
    TaskSignalReady(TaskAddress),
    TaskRestore(TaskRestore),
    AttentionList,
    AttentionAnswer(AttentionAnswer),
    ReviewRemark(ReviewRemark),
    ReviewApprove(TaskAddress),
    ReviewReject(TaskAddress),
}

impl Operation {
    pub fn method(&self) -> &'static str {
        match self {
            Self::Hello(_) => HELLO,
            Self::ProjectAdd(_) => PROJECT_ADD,
            Self::ProjectList => PROJECT_LIST,
            Self::AgentList => AGENT_LIST,
            Self::EventsSubscribe(_) => EVENTS_SUBSCRIBE,
            Self::TaskCreate(_) => TASK_CREATE,
            Self::TaskList(_) => TASK_LIST,
            Self::TaskShow(_) => TASK_SHOW,
            Self::TaskStop(_) => TASK_STOP,
            Self::TaskAbandon(_) => TASK_ABANDON,
            Self::TaskSignalReady(_) => TASK_SIGNAL_READY,
            Self::TaskRestore(_) => TASK_RESTORE,
            Self::AttentionList => ATTENTION_LIST,
            Self::AttentionAnswer(_) => ATTENTION_ANSWER,
            Self::ReviewRemark(_) => REVIEW_REMARK,
            Self::ReviewApprove(_) => REVIEW_APPROVE,
            Self::ReviewReject(_) => REVIEW_REJECT,
        }
    }

    pub fn params(&self) -> Result<Value, serde_json::Error> {
        match self {
            Self::Hello(hello) => serde_json::to_value(hello),
            Self::ProjectAdd(project_add) => serde_json::to_value(project_add),
            Self::ProjectList | Self::AgentList | Self::AttentionList => Ok(Value::Null),
            Self::EventsSubscribe(events_subscribe) => serde_json::to_value(events_subscribe),
            Self::TaskCreate(task_create) => serde_json::to_value(task_create),
            Self::TaskList(task_list) => serde_json::to_value(task_list),
            Self::TaskShow(task)
            | Self::TaskStop(task)
            | Self::TaskAbandon(task)
            | Self::TaskSignalReady(task)
            | Self::ReviewApprove(task)
            | Self::ReviewReject(task) => serde_json::to_value(task),
            Self::TaskRestore(task_restore) => serde_json::to_value(task_restore),
            Self::AttentionAnswer(attention_answer) => serde_json::to_value(attention_answer),
            Self::ReviewRemark(review_remark) => serde_json::to_value(review_remark),
        }
    }

    pub fn read(method: &str, params: Value) -> Result<Self, ResponseError> {
        match method {
            HELLO => params_of(method, params).map(Self::Hello),
            PROJECT_ADD => params_of(method, params).map(Self::ProjectAdd),
            PROJECT_LIST => without_params(method, &params).map(|()| Self::ProjectList),
            AGENT_LIST => without_params(method, &params).map(|()| Self::AgentList),
            EVENTS_SUBSCRIBE => params_of(method, params).map(Self::EventsSubscribe),
            TASK_CREATE => params_of(method, params).map(Self::TaskCreate),
            TASK_LIST => params_of(method, object_of(params)).map(Self::TaskList),
            TASK_SHOW => params_of(method, params).map(Self::TaskShow),
            TASK_STOP => params_of(method, params).map(Self::TaskStop),
            TASK_ABANDON => params_of(method, params).map(Self::TaskAbandon),
            TASK_SIGNAL_READY => params_of(method, params).map(Self::TaskSignalReady),
            TASK_RESTORE => params_of(method, params).map(Self::TaskRestore),
            ATTENTION_LIST => without_params(method, &params).map(|()| Self::AttentionList),
            ATTENTION_ANSWER => params_of(method, params).map(Self::AttentionAnswer),
            REVIEW_REMARK => params_of(method, params).map(Self::ReviewRemark),
            REVIEW_APPROVE => params_of(method, params).map(Self::ReviewApprove),
            REVIEW_REJECT => params_of(method, params).map(Self::ReviewReject),
            _ => Err(ResponseError::method_not_found(method)),
        }
    }
}

fn params_of<Params: DeserializeOwned>(
    method: &str,
    params: Value,
) -> Result<Params, ResponseError> {
    serde_json::from_value(params)
        .map_err(|source| ResponseError::invalid_params(format!("params of `{method}`: {source}")))
}

fn object_of(params: Value) -> Value {
    match params {
        Value::Null => Value::Object(serde_json::Map::new()),
        given => given,
    }
}

fn without_params(method: &str, params: &Value) -> Result<(), ResponseError> {
    let carries_nothing = match params {
        Value::Null => true,
        Value::Object(fields) => fields.is_empty(),
        _ => false,
    };
    if carries_nothing {
        Ok(())
    } else {
        Err(ResponseError::invalid_params(format!(
            "`{method}` takes no params"
        )))
    }
}
