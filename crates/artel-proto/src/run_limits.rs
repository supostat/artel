use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunLimits {
    #[serde(rename = "copy_script")]
    pub copy_script_milliseconds: u64,
    #[serde(rename = "gate_command")]
    pub gate_command_milliseconds: u64,
}
