use super::{SettingsError, TableReader};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelAgent {
    name: String,
    endpoint: String,
    model: Option<String>,
    key_variable: Option<String>,
}

impl ModelAgent {
    pub(super) const KIND: &'static str = "model";
    pub(super) const FIELDS: [&'static str; 2] = ["endpoint", "key_env"];

    pub(super) fn read(name: String, mut section: TableReader<'_>) -> Result<Self, SettingsError> {
        let endpoint = section.take_required("endpoint")?.into_text()?;
        let model = section.take_text("model")?;
        let key_variable = section.take_text("key_env")?;
        section.finish()?;
        Ok(Self {
            name,
            endpoint,
            model,
            key_variable,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    pub fn key_variable(&self) -> Option<&str> {
        self.key_variable.as_deref()
    }
}
