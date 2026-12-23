use serde::Serialize;
use serde_json::Value;

pub(crate) fn wire_value(value: &impl Serialize) -> Value {
    serde_json::to_value(value)
        .unwrap_or_else(|failure| Value::String(format!("unserializable: {failure}")))
}

pub(crate) fn wire_json(value: &impl Serialize) -> String {
    wire_value(value).to_string()
}

pub(crate) fn wire_name(value: &impl Serialize) -> String {
    match wire_value(value) {
        Value::String(name) => name,
        not_a_name => not_a_name.to_string(),
    }
}
