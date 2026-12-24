use serde::de::Error as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json_rpc_version::JsonRpcVersion;
use crate::{Event, Response};

const EVENT_METHOD: &str = "events.event";

#[derive(Debug, Clone, PartialEq)]
pub enum DaemonFrame {
    Response(Response),
    Event(Box<Event>),
}

#[derive(Serialize, Deserialize)]
struct EventLine {
    jsonrpc: JsonRpcVersion,
    method: String,
    params: Event,
}

impl DaemonFrame {
    pub fn to_line(&self) -> Result<String, serde_json::Error> {
        match self {
            Self::Response(response) => serde_json::to_string(response),
            Self::Event(event) => serde_json::to_string(&EventLine {
                jsonrpc: JsonRpcVersion,
                method: EVENT_METHOD.to_owned(),
                params: event.as_ref().clone(),
            }),
        }
    }

    pub fn from_line(line: &str) -> Result<Self, serde_json::Error> {
        let json: Value = serde_json::from_str(line)?;
        if json.get("method").is_none() {
            return serde_json::from_value(json).map(Self::Response);
        }
        let event_line: EventLine = serde_json::from_value(json)?;
        if event_line.method != EVENT_METHOD {
            return Err(serde_json::Error::custom(format!(
                "the daemon notifies with `{EVENT_METHOD}` only, not `{}`",
                event_line.method
            )));
        }
        Ok(Self::Event(Box::new(event_line.params)))
    }
}
