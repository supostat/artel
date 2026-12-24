use std::time::Duration;

use super::{SettingsError, TableReader};

const DEFAULT_OUTPUT_TAIL: u32 = 200;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const DEFAULT_QUICK_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GateSettings {
    pub(super) output_tail: u32,
    pub(super) timeout: Duration,
    pub(super) quick: Vec<String>,
    pub(super) quick_timeout: Duration,
    pub(super) protect: Vec<String>,
    pub(super) count: Option<String>,
}

impl Default for GateSettings {
    fn default() -> Self {
        Self {
            output_tail: DEFAULT_OUTPUT_TAIL,
            timeout: DEFAULT_TIMEOUT,
            quick: Vec::new(),
            quick_timeout: DEFAULT_QUICK_TIMEOUT,
            protect: Vec::new(),
            count: None,
        }
    }
}

impl GateSettings {
    pub(super) fn read(gate_section: Option<TableReader<'_>>) -> Result<Self, SettingsError> {
        let Some(mut gate_section) = gate_section else {
            return Ok(Self::default());
        };
        let output_tail = gate_section
            .take_count("output_tail")?
            .unwrap_or(DEFAULT_OUTPUT_TAIL);
        let timeout = gate_section
            .take_time_limit("timeout")?
            .unwrap_or(DEFAULT_TIMEOUT);
        let quick = gate_section.take_texts("quick")?.unwrap_or_default();
        let quick_timeout = gate_section
            .take_time_limit("quick_timeout")?
            .unwrap_or(DEFAULT_QUICK_TIMEOUT);
        let protect = gate_section.take_texts("protect")?.unwrap_or_default();
        if !protect
            .iter()
            .all(|pattern| stays_inside_the_repository(pattern))
        {
            return Err(gate_section.invalid(
                "protect",
                "a list of path patterns inside the repository: \
                 not empty, not absolute, without `..` and without `:` at the start",
            ));
        }
        let count = gate_section.take_text("count")?;
        if count
            .as_ref()
            .is_some_and(|command| command.trim().is_empty())
        {
            return Err(gate_section.invalid("count", "a command that prints the number of tests"));
        }
        gate_section.finish()?;
        Ok(Self {
            output_tail,
            timeout,
            quick,
            quick_timeout,
            protect,
            count,
        })
    }
}

fn stays_inside_the_repository(path_pattern: &str) -> bool {
    !path_pattern.trim().is_empty()
        && !path_pattern.starts_with(['/', ':'])
        && !path_pattern.split('/').any(|component| component == "..")
}
