use toml::Value;

use super::{SettingsError, TableReader};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisionMode {
    Ask,
}

impl DecisionMode {
    const ASK: &'static str = "ask";

    pub(super) fn read(decisions_section: Option<TableReader<'_>>) -> Result<Self, SettingsError> {
        let Some(mut decisions_section) = decisions_section else {
            return Ok(Self::Ask);
        };
        if let Some(mode) = decisions_section.take_text("mode")?
            && mode != Self::ASK
        {
            return Err(decisions_section
                .later_stage_refusal("mode", &Value::String(mode))
                .unwrap_or_else(|| decisions_section.invalid("mode", "\"ask\"")));
        }
        decisions_section.finish()?;
        Ok(Self::Ask)
    }
}
