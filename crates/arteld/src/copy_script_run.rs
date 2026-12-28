use std::cell::OnceCell;
use std::io;
use std::process::{Child, Command};
use std::sync::Arc;
use std::time::{Duration, Instant};

use artel_agents::Launcher;
use artel_worktree::ScriptWatch;

use crate::shell_stop::ShellStop;

pub struct CopyScriptRun {
    stop: Arc<ShellStop>,
}

pub struct CopyScriptWatch {
    stop: Arc<ShellStop>,
    time_limit: Duration,
    deadline: OnceCell<Option<Instant>>,
    launcher: Launcher,
}

impl CopyScriptRun {
    pub fn with_its_watch(time_limit: Duration, launcher: Launcher) -> (Self, CopyScriptWatch) {
        let stop = Arc::new(ShellStop::default());
        let watch = CopyScriptWatch {
            stop: Arc::clone(&stop),
            time_limit,
            deadline: OnceCell::new(),
            launcher,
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

impl CopyScriptWatch {
    pub fn launch(&self, command: Command) -> io::Result<Child> {
        self.launcher.launch(command)
    }

    pub fn watch(&self, leader_of_the_command: u32) {
        let deadline_of_the_script = *self
            .deadline
            .get_or_init(|| Instant::now().checked_add(self.time_limit));
        self.stop
            .watch(leader_of_the_command, deadline_of_the_script);
    }
}

impl ScriptWatch for CopyScriptWatch {
    fn stop_is_requested(&self) -> bool {
        self.stop.is_requested()
    }

    fn time_is_up(&self) -> bool {
        self.stop.time_is_up()
    }

    fn start_command(&self, command: Command) -> io::Result<Child> {
        let running_command = self.launch(command)?;
        self.watch(running_command.id());
        Ok(running_command)
    }

    fn command_ended(&self) {
        self.stop.forget_the_shell();
    }
}
