use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStage {
    Setup,
    SetupAlone,
    Gate,
    QuickCheck,
    TestCount,
    Teardown,
}

impl CheckStage {
    pub fn is_a_copy_script(self) -> bool {
        matches!(self, Self::Setup | Self::SetupAlone | Self::Teardown)
    }

    pub fn has_the_limit_of_the_gate_in_a_task(self) -> bool {
        matches!(self, Self::Gate | Self::TestCount)
    }
}
