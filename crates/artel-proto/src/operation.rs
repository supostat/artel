use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::{EventsSubscribe, Hello, ProjectAdd, ResponseError};

pub const PROTOCOL_VERSION: u32 = 1;

const HELLO: &str = "hello";
const PROJECT_ADD: &str = "project.add";
const PROJECT_LIST: &str = "project.list";
const AGENT_LIST: &str = "agent.list";
const EVENTS_SUBSCRIBE: &str = "events.subscribe";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Operation {
    Hello(Hello),
    ProjectAdd(ProjectAdd),
    ProjectList,
    AgentList,
    EventsSubscribe(EventsSubscribe),
}

impl Operation {
    pub fn method(&self) -> &'static str {
        match self {
            Self::Hello(_) => HELLO,
            Self::ProjectAdd(_) => PROJECT_ADD,
            Self::ProjectList => PROJECT_LIST,
            Self::AgentList => AGENT_LIST,
            Self::EventsSubscribe(_) => EVENTS_SUBSCRIBE,
        }
    }

    pub fn params(&self) -> Result<Value, serde_json::Error> {
        match self {
            Self::Hello(hello) => serde_json::to_value(hello),
            Self::ProjectAdd(project_add) => serde_json::to_value(project_add),
            Self::ProjectList | Self::AgentList => Ok(Value::Null),
            Self::EventsSubscribe(events_subscribe) => serde_json::to_value(events_subscribe),
        }
    }

    pub fn read(method: &str, params: Value) -> Result<Self, ResponseError> {
        match method {
            HELLO => params_of(method, params).map(Self::Hello),
            PROJECT_ADD => params_of(method, params).map(Self::ProjectAdd),
            PROJECT_LIST => without_params(method, &params).map(|()| Self::ProjectList),
            AGENT_LIST => without_params(method, &params).map(|()| Self::AgentList),
            EVENTS_SUBSCRIBE => params_of(method, params).map(Self::EventsSubscribe),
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
