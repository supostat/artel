use std::cell::OnceCell;
use std::sync::Arc;
use std::time::{Duration, Instant};

use artel_worktree::ScriptWatch;

use crate::shell_stop::ShellStop;

pub struct CopyScriptRun {
    stop: Arc<ShellStop>,
}

pub struct CopyScriptWatch {
    stop: Arc<ShellStop>,
    time_limit: Duration,
    deadline: OnceCell<Option<Instant>>,
}

impl CopyScriptRun {
    pub fn with_its_watch(time_limit: Duration) -> (Self, CopyScriptWatch) {
        let stop = Arc::new(ShellStop::default());
        let watch = CopyScriptWatch {
            stop: Arc::clone(&stop),
            time_limit,
            deadline: OnceCell::new(),
        };
        (Self { stop }, watch)
    }

    pub fn stop(&self) {
        self.stop.request();
    }
}

impl Drop for CopyScriptRun {
    fn drop(&mut self) {
        self.stop();
    }
}

impl ScriptWatch for CopyScriptWatch {
    fn stop_is_requested(&self) -> bool {
        self.stop.is_requested()
    }

    fn time_is_up(&self) -> bool {
        self.stop.time_is_up()
    }

    fn command_started(&self, shell: u32) {
        let deadline_of_the_script = *self
            .deadline
            .get_or_init(|| Instant::now().checked_add(self.time_limit));
        self.stop.watch(shell, deadline_of_the_script);
    }

    fn command_ended(&self) {
        self.stop.forget_the_shell();
    }
}
