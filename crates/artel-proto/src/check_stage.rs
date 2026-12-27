use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStage {
    Setup,
    Gate,
    TestCount,
    Teardown,
}

impl CheckStage {
    pub fn is_a_copy_script(self) -> bool {
        matches!(self, Self::Setup | Self::Teardown)
    }
}
