use serde::Serialize;

pub fn wire_name(named: &impl Serialize) -> Result<String, serde_json::Error> {
    let written = serde_json::to_value(named)?;
    Ok(written
        .as_str()
        .map_or_else(|| written.to_string(), str::to_owned))
}
