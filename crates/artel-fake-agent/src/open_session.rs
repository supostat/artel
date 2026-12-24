use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::watch;

use super::tool_servers::ToolServers;

pub(crate) struct OpenSession {
    directory: PathBuf,
    tool_servers: Arc<ToolServers>,
    cancel_turn: Option<watch::Sender<bool>>,
}

impl OpenSession {
    pub(crate) fn in_directory(directory: PathBuf, tool_servers: ToolServers) -> Self {
        Self {
            directory,
            tool_servers: Arc::new(tool_servers),
            cancel_turn: None,
        }
    }

    pub(crate) fn has_turn_in_progress(&self) -> bool {
        self.cancel_turn.is_some()
    }

    pub(crate) fn begin_turn(
        &mut self,
        cancel: watch::Sender<bool>,
    ) -> (PathBuf, Arc<ToolServers>) {
        self.cancel_turn = Some(cancel);
        (self.directory.clone(), Arc::clone(&self.tool_servers))
    }

    pub(crate) fn cancel_turn(&self) {
        if let Some(cancel) = &self.cancel_turn {
            cancel.send_replace(true);
        }
    }

    pub(crate) fn end_turn(&mut self) {
        self.cancel_turn = None;
    }
}
