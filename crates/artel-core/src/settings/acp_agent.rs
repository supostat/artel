use super::{SettingsError, TableReader};

const VARIABLES_SET_BY_THE_HARNESS: &str = "GIT_CONFIG_";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcpAgent {
    name: String,
    program: String,
    arguments: Vec<String>,
    model: Option<String>,
    environment_variables: Vec<String>,
}

impl AcpAgent {
    pub(super) const KIND: &'static str = "acp";
    pub(super) const FIELDS: [&'static str; 3] = ["command", "args", "env"];

    pub(super) fn read(name: String, mut section: TableReader<'_>) -> Result<Self, SettingsError> {
        let mut command = section.take_required("command")?.into_texts()?.into_iter();
        let Some(program) = command.next() else {
            return Err(
                section.invalid("command", "a non-empty list: the program and its arguments")
            );
        };
        let mut arguments: Vec<String> = command.collect();
        arguments.extend(section.take_texts("args")?.unwrap_or_default());
        let model = section.take_text("model")?;
        let environment_variables = section.take_texts("env")?.unwrap_or_default();
        if let Some(variable) = environment_variables
            .iter()
            .find(|variable| variable.starts_with(VARIABLES_SET_BY_THE_HARNESS))
        {
            return Err(SettingsError::ReservedEnvironmentVariable {
                location: section.location_of("env"),
                variable: variable.clone(),
            });
        }
        section.finish()?;
        Ok(Self {
            name,
            program,
            arguments,
            model,
            environment_variables,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn program(&self) -> &str {
        &self.program
    }

    pub fn arguments(&self) -> &[String] {
        &self.arguments
    }

    pub fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    pub fn environment_variables(&self) -> &[String] {
        &self.environment_variables
    }
}
