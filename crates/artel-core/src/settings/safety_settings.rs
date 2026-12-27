use super::named_variables::read_named_variables;
use super::{SettingsError, TableReader};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct SafetySettings {
    pub(super) environment_variables: Vec<String>,
}

impl SafetySettings {
    pub(super) fn read(safety_section: Option<TableReader<'_>>) -> Result<Self, SettingsError> {
        let Some(mut safety_section) = safety_section else {
            return Ok(Self::default());
        };
        let environment_variables = read_named_variables(&mut safety_section)?;
        safety_section.finish()?;
        Ok(Self {
            environment_variables,
        })
    }
}
