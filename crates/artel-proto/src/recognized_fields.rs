use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{BodyReference, Event, Occurrence};

#[derive(Serialize, Deserialize)]
pub(crate) struct RecognizedFields {
    #[serde(rename = "v")]
    pub(crate) schema_version: u32,
    #[serde(rename = "seq")]
    pub(crate) sequence_number: u64,
    pub(crate) project: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) body: Option<BodyReference>,
    #[serde(flatten)]
    pub(crate) occurrence: Occurrence,
}

impl RecognizedFields {
    pub(crate) fn to_json_fields(&self) -> Result<Map<String, Value>, serde_json::Error> {
        serde_json::from_value(serde_json::to_value(self)?)
    }
}

impl From<&Event> for RecognizedFields {
    fn from(event: &Event) -> Self {
        Self {
            schema_version: event.schema_version,
            sequence_number: event.sequence_number,
            project: event.project.clone(),
            body: event.body.clone(),
            occurrence: event.occurrence.clone(),
        }
    }
}
