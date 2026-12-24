use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::ResponseError;
use crate::json_rpc_version::JsonRpcVersion;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub id: Option<u64>,
    pub outcome: Result<Value, ResponseError>,
}

#[derive(Serialize, Deserialize)]
struct ResponseLine {
    jsonrpc: JsonRpcVersion,
    id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<ResponseError>,
}

impl Response {
    pub fn success(id: u64, result: Value) -> Self {
        Self {
            id: Some(id),
            outcome: Ok(result),
        }
    }

    pub fn failure(id: Option<u64>, error: ResponseError) -> Self {
        Self {
            id,
            outcome: Err(error),
        }
    }
}

impl Serialize for Response {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let (result, error) = match &self.outcome {
            Ok(result) => (Some(result.clone()), None),
            Err(error) => (None, Some(error.clone())),
        };
        ResponseLine {
            jsonrpc: JsonRpcVersion,
            id: self.id,
            result,
            error,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Response {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let response_line = ResponseLine::deserialize(deserializer)?;
        let outcome = match response_line.error {
            Some(error) => Err(error),
            None => Ok(response_line.result.unwrap_or(Value::Null)),
        };
        Ok(Self {
            id: response_line.id,
            outcome,
        })
    }
}
