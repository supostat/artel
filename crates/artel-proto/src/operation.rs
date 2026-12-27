use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::{
    AttentionAnswer, CheckedProject, EventsSubscribe, Hello, ProjectAdd, QueueEdit, QueueRemove,
    ResponseError, ReviewRemark, SessionSend, SessionSetMode, StatsGates, TaskAddress,
    TaskChangeSteps, TaskCreate, TaskList, TaskReopen, TaskRestore, TaskReturnToStep, WorktreeList,
    WorktreeRemove,
};

pub const PROTOCOL_VERSION: u32 = 1;

const HELLO: &str = "hello";
const PROJECT_ADD: &str = "project.add";
const PROJECT_LIST: &str = "project.list";
const PROJECT_CHECK: &str = "project.check";
const PROJECT_CHECK_STOP: &str = "project.check_stop";
const PROJECT_READINESS: &str = "project.readiness";
const AGENT_LIST: &str = "agent.list";
const EVENTS_SUBSCRIBE: &str = "events.subscribe";
const TASK_CREATE: &str = "task.create";
const TASK_REOPEN: &str = "task.reopen";
const TASK_LIST: &str = "task.list";
const TASK_SHOW: &str = "task.show";
const TASK_STOP: &str = "task.stop";
const TASK_ABANDON: &str = "task.abandon";
const TASK_SIGNAL_READY: &str = "task.signal_ready";
const TASK_SKIP_STEP: &str = "task.skip_step";
const TASK_RETURN_TO_STEP: &str = "task.return_to_step";
const TASK_PAUSE: &str = "task.pause";
const TASK_RESUME: &str = "task.resume";
const TASK_STEPS: &str = "task.steps";
const TASK_CHANGE_STEPS: &str = "task.change_steps";
const TASK_RESTORE: &str = "task.restore";
const SESSION_SEND: &str = "session.send";
const SESSION_SET_MODE: &str = "session.set_mode";
const QUEUE_LIST: &str = "queue.list";
const QUEUE_EDIT: &str = "queue.edit";
const QUEUE_REMOVE: &str = "queue.remove";
const ATTENTION_LIST: &str = "attention.list";
const ATTENTION_ANSWER: &str = "attention.answer";
const REVIEW_REMARK: &str = "review.remark";
const REVIEW_APPROVE: &str = "review.approve";
const REVIEW_REJECT: &str = "review.reject";
const STATS_GATES: &str = "stats.gates";
const WORKTREE_LIST: &str = "worktree.list";
const WORKTREE_REMOVE: &str = "worktree.remove";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Operation {
    Hello(Hello),
    ProjectAdd(ProjectAdd),
    ProjectList,
    ProjectCheck(CheckedProject),
    ProjectCheckStop(CheckedProject),
    ProjectReadiness(CheckedProject),
    AgentList,
    EventsSubscribe(EventsSubscribe),
    TaskCreate(TaskCreate),
    TaskReopen(TaskReopen),
    TaskList(TaskList),
    TaskShow(TaskAddress),
    TaskStop(TaskAddress),
    TaskAbandon(TaskAddress),
    TaskSignalReady(TaskAddress),
    TaskSkipStep(TaskAddress),
    TaskReturnToStep(TaskReturnToStep),
    TaskPause(TaskAddress),
    TaskResume(TaskAddress),
    TaskSteps(TaskAddress),
    TaskChangeSteps(TaskChangeSteps),
    TaskRestore(TaskRestore),
    SessionSend(SessionSend),
    SessionSetMode(SessionSetMode),
    QueueList(TaskAddress),
    QueueEdit(QueueEdit),
    QueueRemove(QueueRemove),
    AttentionList,
    AttentionAnswer(AttentionAnswer),
    ReviewRemark(ReviewRemark),
    ReviewApprove(TaskAddress),
    ReviewReject(TaskAddress),
    StatsGates(StatsGates),
    WorktreeList(WorktreeList),
    WorktreeRemove(WorktreeRemove),
}

impl Operation {
    pub fn method(&self) -> &'static str {
        match self {
            Self::Hello(_) => HELLO,
            Self::ProjectAdd(_) => PROJECT_ADD,
            Self::ProjectList => PROJECT_LIST,
            Self::ProjectCheck(_) => PROJECT_CHECK,
            Self::ProjectCheckStop(_) => PROJECT_CHECK_STOP,
            Self::ProjectReadiness(_) => PROJECT_READINESS,
            Self::AgentList => AGENT_LIST,
            Self::EventsSubscribe(_) => EVENTS_SUBSCRIBE,
            Self::TaskCreate(_) => TASK_CREATE,
            Self::TaskReopen(_) => TASK_REOPEN,
            Self::TaskList(_) => TASK_LIST,
            Self::TaskShow(_) => TASK_SHOW,
            Self::TaskStop(_) => TASK_STOP,
            Self::TaskAbandon(_) => TASK_ABANDON,
            Self::TaskSignalReady(_) => TASK_SIGNAL_READY,
            Self::TaskSkipStep(_) => TASK_SKIP_STEP,
            Self::TaskReturnToStep(_) => TASK_RETURN_TO_STEP,
            Self::TaskPause(_) => TASK_PAUSE,
            Self::TaskResume(_) => TASK_RESUME,
            Self::TaskSteps(_) => TASK_STEPS,
            Self::TaskChangeSteps(_) => TASK_CHANGE_STEPS,
            Self::TaskRestore(_) => TASK_RESTORE,
            Self::SessionSend(_) => SESSION_SEND,
            Self::SessionSetMode(_) => SESSION_SET_MODE,
            Self::QueueList(_) => QUEUE_LIST,
            Self::QueueEdit(_) => QUEUE_EDIT,
            Self::QueueRemove(_) => QUEUE_REMOVE,
            Self::AttentionList => ATTENTION_LIST,
            Self::AttentionAnswer(_) => ATTENTION_ANSWER,
            Self::ReviewRemark(_) => REVIEW_REMARK,
            Self::ReviewApprove(_) => REVIEW_APPROVE,
            Self::ReviewReject(_) => REVIEW_REJECT,
            Self::StatsGates(_) => STATS_GATES,
            Self::WorktreeList(_) => WORKTREE_LIST,
            Self::WorktreeRemove(_) => WORKTREE_REMOVE,
        }
    }

    pub fn params(&self) -> Result<Value, serde_json::Error> {
        match self {
            Self::Hello(hello) => serde_json::to_value(hello),
            Self::ProjectAdd(project_add) => serde_json::to_value(project_add),
            Self::ProjectList | Self::AgentList | Self::AttentionList => Ok(Value::Null),
            Self::ProjectCheck(checked_project)
            | Self::ProjectCheckStop(checked_project)
            | Self::ProjectReadiness(checked_project) => serde_json::to_value(checked_project),
            Self::EventsSubscribe(events_subscribe) => serde_json::to_value(events_subscribe),
            Self::TaskCreate(task_create) => serde_json::to_value(task_create),
            Self::TaskReopen(task_reopen) => serde_json::to_value(task_reopen),
            Self::TaskList(task_list) => serde_json::to_value(task_list),
            Self::TaskShow(task)
            | Self::TaskStop(task)
            | Self::TaskAbandon(task)
            | Self::TaskSignalReady(task)
            | Self::TaskSkipStep(task)
            | Self::TaskPause(task)
            | Self::TaskResume(task)
            | Self::TaskSteps(task)
            | Self::QueueList(task)
            | Self::ReviewApprove(task)
            | Self::ReviewReject(task) => serde_json::to_value(task),
            Self::TaskReturnToStep(return_to_step) => serde_json::to_value(return_to_step),
            Self::TaskChangeSteps(change_steps) => serde_json::to_value(change_steps),
            Self::TaskRestore(task_restore) => serde_json::to_value(task_restore),
            Self::AttentionAnswer(attention_answer) => serde_json::to_value(attention_answer),
            Self::ReviewRemark(review_remark) => serde_json::to_value(review_remark),
            Self::SessionSend(session_send) => serde_json::to_value(session_send),
            Self::SessionSetMode(session_set_mode) => serde_json::to_value(session_set_mode),
            Self::QueueEdit(queue_edit) => serde_json::to_value(queue_edit),
            Self::QueueRemove(queue_remove) => serde_json::to_value(queue_remove),
            Self::StatsGates(stats_gates) => serde_json::to_value(stats_gates),
            Self::WorktreeList(worktree_list) => serde_json::to_value(worktree_list),
            Self::WorktreeRemove(worktree_remove) => serde_json::to_value(worktree_remove),
        }
    }

    pub fn read(method: &str, params: Value) -> Result<Self, ResponseError> {
        match method {
            HELLO => params_of(method, params).map(Self::Hello),
            PROJECT_ADD => params_of(method, params).map(Self::ProjectAdd),
            PROJECT_LIST => without_params(method, &params).map(|()| Self::ProjectList),
            PROJECT_CHECK => params_of(method, params).map(Self::ProjectCheck),
            PROJECT_CHECK_STOP => params_of(method, params).map(Self::ProjectCheckStop),
            PROJECT_READINESS => params_of(method, params).map(Self::ProjectReadiness),
            AGENT_LIST => without_params(method, &params).map(|()| Self::AgentList),
            EVENTS_SUBSCRIBE => params_of(method, params).map(Self::EventsSubscribe),
            TASK_CREATE => params_of(method, params).map(Self::TaskCreate),
            TASK_REOPEN => params_of(method, params).map(Self::TaskReopen),
            TASK_LIST => params_of(method, object_of(params)).map(Self::TaskList),
            TASK_SHOW => params_of(method, params).map(Self::TaskShow),
            TASK_STOP => params_of(method, params).map(Self::TaskStop),
            TASK_ABANDON => params_of(method, params).map(Self::TaskAbandon),
            TASK_SIGNAL_READY => params_of(method, params).map(Self::TaskSignalReady),
            TASK_SKIP_STEP => params_of(method, params).map(Self::TaskSkipStep),
            TASK_RETURN_TO_STEP => params_of(method, params).map(Self::TaskReturnToStep),
            TASK_PAUSE => params_of(method, params).map(Self::TaskPause),
            TASK_RESUME => params_of(method, params).map(Self::TaskResume),
            TASK_STEPS => params_of(method, params).map(Self::TaskSteps),
            TASK_CHANGE_STEPS => params_of(method, params).map(Self::TaskChangeSteps),
            TASK_RESTORE => params_of(method, params).map(Self::TaskRestore),
            SESSION_SEND => params_of(method, params).map(Self::SessionSend),
            SESSION_SET_MODE => params_of(method, params).map(Self::SessionSetMode),
            QUEUE_LIST => params_of(method, params).map(Self::QueueList),
            QUEUE_EDIT => params_of(method, params).map(Self::QueueEdit),
            QUEUE_REMOVE => params_of(method, params).map(Self::QueueRemove),
            ATTENTION_LIST => without_params(method, &params).map(|()| Self::AttentionList),
            ATTENTION_ANSWER => params_of(method, params).map(Self::AttentionAnswer),
            REVIEW_REMARK => params_of(method, params).map(Self::ReviewRemark),
            REVIEW_APPROVE => params_of(method, params).map(Self::ReviewApprove),
            REVIEW_REJECT => params_of(method, params).map(Self::ReviewReject),
            STATS_GATES => params_of(method, object_of(params)).map(Self::StatsGates),
            WORKTREE_LIST => params_of(method, params).map(Self::WorktreeList),
            WORKTREE_REMOVE => params_of(method, params).map(Self::WorktreeRemove),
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
