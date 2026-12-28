use artel_proto::{VARIABLE_WITH_THE_NAME_OF_THE_AGENT, VARIABLE_WITH_THE_PATH_OF_THE_STACK_STATE};

use super::{SettingsError, TableReader};

const FIELD: &str = "env";
const GIT_SETTINGS_OF_THE_HARNESS: &str = "GIT_CONFIG_";

pub(super) fn read_named_variables(
    section: &mut TableReader<'_>,
) -> Result<Vec<String>, SettingsError> {
    let variables = section.take_texts(FIELD)?.unwrap_or_default();
    if !variables
        .iter()
        .all(|variable| is_a_name_without_a_value(variable))
    {
        return Err(section.invalid(
            FIELD,
            "a list of variable names without values: not empty, without `=`",
        ));
    }
    match variables
        .iter()
        .find(|variable| is_set_by_the_harness(variable))
    {
        Some(variable) => Err(SettingsError::ReservedEnvironmentVariable {
            location: section.location_of(FIELD),
            variable: variable.clone(),
        }),
        None => Ok(variables),
    }
}

pub(crate) fn can_be_named_in_a_list(variable: &str) -> bool {
    is_a_name_without_a_value(variable) && !is_set_by_the_harness(variable)
}

fn is_a_name_without_a_value(variable: &str) -> bool {
    !variable.trim().is_empty() && !variable.contains('=')
}

fn is_set_by_the_harness(variable: &str) -> bool {
    variable == VARIABLE_WITH_THE_NAME_OF_THE_AGENT
        || variable == VARIABLE_WITH_THE_PATH_OF_THE_STACK_STATE
        || variable.starts_with(GIT_SETTINGS_OF_THE_HARNESS)
}
