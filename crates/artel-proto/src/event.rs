use serde::de::Error as _;
use serde::ser::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::recognized_fields::RecognizedFields;
use crate::{BodyReference, EventKind, Occurrence};

pub const SCHEMA_VERSION: u32 = 1;

const KIND_FIELD: &str = "type";

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub schema_version: u32,
    pub sequence_number: u64,
    pub project: String,
    pub body: Option<BodyReference>,
    pub occurrence: Occurrence,
    pub unknown_fields: Map<String, Value>,
}

impl Event {
    pub fn new(
        sequence_number: u64,
        project: impl Into<String>,
        occurrence: Occurrence,
        body: Option<BodyReference>,
    ) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            sequence_number,
            project: project.into(),
            body,
            occurrence,
            unknown_fields: Map::new(),
        }
    }
}

impl Serialize for Event {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut json_fields = RecognizedFields::from(self)
            .to_json_fields()
            .map_err(S::Error::custom)?;
        json_fields.extend(self.unknown_fields.clone());
        json_fields.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Event {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut unknown_fields = Map::<String, Value>::deserialize(deserializer)?;
        let recognized: RecognizedFields =
            serde_json::from_value(Value::Object(unknown_fields.clone()))
                .map_err(D::Error::custom)?;
        let kind_is_unrecognized = recognized.occurrence.kind == EventKind::Unrecognized;
        for field in recognized
            .to_json_fields()
            .map_err(D::Error::custom)?
            .keys()
        {
            let names_the_unrecognized_kind = kind_is_unrecognized && field == KIND_FIELD;
            if !names_the_unrecognized_kind {
                unknown_fields.remove(field);
            }
        }
        Ok(Self {
            schema_version: recognized.schema_version,
            sequence_number: recognized.sequence_number,
            project: recognized.project,
            body: recognized.body,
            occurrence: recognized.occurrence,
            unknown_fields,
        })
    }
}
