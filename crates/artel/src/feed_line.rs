use artel_proto::Event;
use serde_json::{Map, Value};

const KIND_FIELD: &str = "type";
const FIELDS_SHOWN_AT_THE_START_OF_THE_LINE: [&str; 4] = ["v", "seq", "time", "project"];

pub fn feed_line(event: &Event) -> Result<String, serde_json::Error> {
    let mut fields: Map<String, Value> = serde_json::from_value(serde_json::to_value(event)?)?;
    for field in FIELDS_SHOWN_AT_THE_START_OF_THE_LINE {
        fields.remove(field);
    }
    let kind = fields.remove(KIND_FIELD).unwrap_or(Value::Null);
    let kind = kind
        .as_str()
        .map_or_else(|| kind.to_string(), str::to_owned);
    let mut line = format!(
        "{}/{} {} {kind}",
        event.project, event.sequence_number, event.occurrence.time
    );
    for (name, value) in fields {
        line.push_str(&format!(" {name}={value}"));
    }
    Ok(line)
}
