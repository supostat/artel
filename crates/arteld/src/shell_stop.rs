use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use artel_agents::end_process_tree;
use rustix::process::Pid;

#[derive(Default)]
pub struct ShellStop {
    requested: AtomicBool,
    shell_of_the_running_command: Mutex<Option<Pid>>,
}

impl ShellStop {
    pub fn request(&self) {
        self.requested.store(true, Ordering::SeqCst);
        if let Some(shell) = *self.running_shell() {
            end_process_tree(shell);
        }
    }

    pub fn is_requested(&self) -> bool {
        self.requested.load(Ordering::SeqCst)
    }

    pub fn watch(&self, shell: u32) {
        let Some(shell) = i32::try_from(shell).ok().and_then(Pid::from_raw) else {
            return;
        };
        let mut running_shell = self.running_shell();
        *running_shell = Some(shell);
        if self.is_requested() {
            end_process_tree(shell);
        }
    }

    pub fn forget_the_shell(&self) {
        *self.running_shell() = None;
    }

    fn running_shell(&self) -> MutexGuard<'_, Option<Pid>> {
        self.shell_of_the_running_command
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}
