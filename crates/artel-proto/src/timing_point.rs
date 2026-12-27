use serde::{Deserialize, Serialize};

use crate::{MeasuredCommand, PointState, RunLimits};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimingPoint {
    #[serde(flatten)]
    pub state: PointState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<RunLimits>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<MeasuredCommand>,
}

impl TimingPoint {
    pub fn milliseconds_of_the_longest_copy_script(&self) -> u64 {
        self.commands
            .chunk_by(|command, next| command.copy == next.copy && command.stage == next.stage)
            .filter(|script| script[0].stage.is_a_copy_script())
            .map(|script| {
                script
                    .iter()
                    .map(|command| command.duration_milliseconds)
                    .sum()
            })
            .max()
            .unwrap_or(0)
    }

    pub fn milliseconds_of_the_longest_gate_command(&self) -> u64 {
        self.commands
            .iter()
            .filter(|command| command.stage.has_the_limit_of_the_gate_in_a_task())
            .map(|command| command.duration_milliseconds)
            .max()
            .unwrap_or(0)
    }
}
