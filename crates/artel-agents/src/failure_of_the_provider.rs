use agent_client_protocol::{Error, ErrorCode};
use artel_proto::ProviderFailure;
use serde_json::Value;

const FIELD_OF_THE_ERROR_KIND: &str = "errorKind";
const KINDS_OF_AN_UNAVAILABLE_PROVIDER: [&str; 2] = ["server_error", "overloaded"];

pub(crate) fn failure_of_the_provider(error: &Error) -> Option<ProviderFailure> {
    if error.code == ErrorCode::AUTH_REQUIRED {
        return Some(ProviderFailure::SignInRequired);
    }
    let kind = error
        .data
        .as_ref()?
        .get(FIELD_OF_THE_ERROR_KIND)
        .and_then(Value::as_str)?;
    KINDS_OF_AN_UNAVAILABLE_PROVIDER
        .contains(&kind)
        .then_some(ProviderFailure::ProviderUnavailable)
}
