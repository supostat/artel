use serde::{Deserialize, Serialize};

use crate::{CheckStage, CheckedCopy, MeasuredCommand, PointState, RunLimits};

const SCRIPTS_OF_THE_COPIES: [(CheckedCopy, CheckStage); 4] = [
    (CheckedCopy::First, CheckStage::Setup),
    (CheckedCopy::First, CheckStage::Teardown),
    (CheckedCopy::Second, CheckStage::Setup),
    (CheckedCopy::Second, CheckStage::Teardown),
];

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
        SCRIPTS_OF_THE_COPIES
            .into_iter()
            .map(|(copy, stage)| {
                self.commands
                    .iter()
                    .filter(|command| command.copy == copy && command.stage == stage)
                    .map(|command| command.duration_milliseconds)
                    .sum()
            })
            .max()
            .unwrap_or(0)
    }

    pub fn milliseconds_of_the_longest_gate_command(&self) -> u64 {
        self.commands
            .iter()
            .filter(|command| !command.stage.is_a_copy_script())
            .map(|command| command.duration_milliseconds)
            .max()
            .unwrap_or(0)
    }
}
