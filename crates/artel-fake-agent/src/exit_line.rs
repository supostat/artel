use agent_client_protocol::{Error, UntypedMessage};
use serde::{Deserialize, Serialize};

const METHOD: &str = "_artel_fake_agent/exit";

#[derive(Deserialize)]
pub(crate) struct ExitLine {
    method: String,
    params: ExitParameters,
}

#[derive(Serialize, Deserialize)]
struct ExitParameters {
    code: i32,
}

impl ExitLine {
    pub(crate) fn notification(code: i32) -> Result<UntypedMessage, Error> {
        UntypedMessage::new(METHOD, ExitParameters { code })
    }

    pub(crate) fn code_in(outgoing_line: &str) -> Option<i32> {
        match serde_json::from_str::<Self>(outgoing_line) {
            Ok(line) if line.method == METHOD => Some(line.params.code),
            _ => None,
        }
    }
}
