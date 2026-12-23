use std::path::PathBuf;

use tokio::sync::watch;

pub(crate) struct OpenSession {
    directory: PathBuf,
    cancel_turn: Option<watch::Sender<bool>>,
}

impl OpenSession {
    pub(crate) fn in_directory(directory: PathBuf) -> Self {
        Self {
            directory,
            cancel_turn: None,
        }
    }

    pub(crate) fn has_turn_in_progress(&self) -> bool {
        self.cancel_turn.is_some()
    }

    pub(crate) fn begin_turn(&mut self, cancel: watch::Sender<bool>) -> PathBuf {
        self.cancel_turn = Some(cancel);
        self.directory.clone()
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
