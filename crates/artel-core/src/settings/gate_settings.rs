use std::time::Duration;

use super::{SettingsError, TableReader};

const DEFAULT_OUTPUT_TAIL: u32 = 200;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct GateSettings {
    pub(super) output_tail: u32,
    pub(super) timeout: Duration,
}

impl GateSettings {
    pub(super) fn read(gate_section: Option<TableReader<'_>>) -> Result<Self, SettingsError> {
        let Some(mut gate_section) = gate_section else {
            return Ok(Self {
                output_tail: DEFAULT_OUTPUT_TAIL,
                timeout: DEFAULT_TIMEOUT,
            });
        };
        let output_tail = gate_section
            .take_count("output_tail")?
            .unwrap_or(DEFAULT_OUTPUT_TAIL);
        let timeout = gate_section
            .take_time_limit("timeout")?
            .unwrap_or(DEFAULT_TIMEOUT);
        gate_section.finish()?;
        Ok(Self {
            output_tail,
            timeout,
        })
    }
}
