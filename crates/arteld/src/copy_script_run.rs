use std::sync::Arc;

use artel_worktree::ScriptWatch;

use crate::shell_stop::ShellStop;

pub struct CopyScriptRun {
    stop: Arc<ShellStop>,
}

pub struct CopyScriptWatch {
    stop: Arc<ShellStop>,
}

impl CopyScriptRun {
    pub fn with_its_watch() -> (Self, CopyScriptWatch) {
        let stop = Arc::new(ShellStop::default());
        let watch = CopyScriptWatch {
            stop: Arc::clone(&stop),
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

    fn command_started(&self, shell: u32) {
        self.stop.watch(shell);
    }

    fn command_ended(&self) {
        self.stop.forget_the_shell();
    }
}
