use serde::{Deserialize, Serialize};

use crate::{CommandKind, CommandSource};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundCommand {
    pub command: String,
    pub kinds: Vec<CommandKind>,
    pub source: CommandSource,
}
