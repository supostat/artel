use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::EventKind;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Occurrence {
    pub time: Timestamp,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attempt: Option<u64>,
    #[serde(rename = "duration", skip_serializing_if = "Option::is_none")]
    pub duration_milliseconds: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Value>,
    #[serde(rename = "config_rev", skip_serializing_if = "Option::is_none")]
    pub config_revision: Option<String>,
    #[serde(flatten)]
    pub kind: EventKind,
}

impl Occurrence {
    pub fn new(time: Timestamp, kind: EventKind) -> Self {
        Self {
            time,
            task: None,
            step: None,
            role: None,
            agent: None,
            model: None,
            turn: None,
            attempt: None,
            duration_milliseconds: None,
            usage: None,
            config_revision: None,
            kind,
        }
    }
}
