use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json_rpc_version::JsonRpcVersion;
use crate::{Operation, Response, ResponseError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub id: u64,
    pub operation: Operation,
}

#[derive(Serialize, Deserialize)]
struct RequestLine {
    jsonrpc: JsonRpcVersion,
    id: u64,
    method: String,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    params: Value,
}

impl Request {
    pub fn to_line(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(&RequestLine {
            jsonrpc: JsonRpcVersion,
            id: self.id,
            method: self.operation.method().to_owned(),
            params: self.operation.params()?,
        })
    }

    pub fn from_line(line: &str) -> Result<Self, Response> {
        let json: Value = serde_json::from_str(line).map_err(|source| {
            Response::failure(None, ResponseError::parse_error(source.to_string()))
        })?;
        let id = json.get("id").and_then(Value::as_u64);
        let request_line: RequestLine = serde_json::from_value(json).map_err(|source| {
            Response::failure(id, ResponseError::invalid_request(source.to_string()))
        })?;
        let operation = Operation::read(&request_line.method, request_line.params)
            .map_err(|refusal| Response::failure(Some(request_line.id), refusal))?;
        Ok(Self {
            id: request_line.id,
            operation,
        })
    }
}
