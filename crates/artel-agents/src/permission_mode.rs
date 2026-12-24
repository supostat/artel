use agent_client_protocol::v1::schema::{SessionModeId, SessionModeState};

pub(crate) fn mode_to_set(
    described: Option<&str>,
    declared: Option<&SessionModeState>,
) -> Result<Option<SessionModeId>, String> {
    match (described, declared) {
        (None, None) => Ok(None),
        (Some(described), None) => Err(format!(
            "the description of the agent names the permission mode `{described}`, but the agent \
             declares no modes"
        )),
        (None, Some(declared)) => Err(format!(
            "the agent would work in its mode `{}`: name the permission mode in the field \
             `permission_mode` of its description, one of {}",
            declared.current_mode_id.0,
            names_of_modes(declared)
        )),
        (Some(described), Some(declared)) => declared
            .available_modes
            .iter()
            .find(|mode| *mode.id.0 == *described)
            .map(|mode| Some(mode.id.clone()))
            .ok_or_else(|| {
                format!(
                    "the agent declares no permission mode `{described}`, it declares {}",
                    names_of_modes(declared)
                )
            }),
    }
}

fn names_of_modes(declared: &SessionModeState) -> String {
    declared
        .available_modes
        .iter()
        .map(|mode| format!("`{}`", mode.id.0))
        .collect::<Vec<_>>()
        .join(", ")
}
