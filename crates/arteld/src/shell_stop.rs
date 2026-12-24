use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;

use artel_agents::end_process_tree;
use rustix::process::Pid;

#[derive(Default)]
pub struct ShellStop {
    watched: Mutex<WatchedShell>,
    command_ended: Condvar,
}

#[derive(Default)]
struct WatchedShell {
    requested: bool,
    time_is_up: bool,
    last_command: u64,
    running: Option<Pid>,
}

impl ShellStop {
    pub fn request(&self) {
        let mut watched = self.watched();
        watched.requested = true;
        if let Some(shell) = watched.running {
            end_process_tree(shell);
        }
    }

    pub fn is_requested(&self) -> bool {
        self.watched().requested
    }

    pub fn time_is_up(&self) -> bool {
        self.watched().time_is_up
    }

    pub fn watch(self: &Arc<Self>, shell: u32, deadline: Option<Instant>) {
        let Some(shell) = i32::try_from(shell).ok().and_then(Pid::from_raw) else {
            return;
        };
        let mut watched = self.watched();
        watched.running = Some(shell);
        watched.time_is_up = false;
        watched.last_command += 1;
        if watched.requested {
            end_process_tree(shell);
            return;
        }
        if let Some(deadline) = deadline {
            let command = watched.last_command;
            let stop = Arc::clone(self);
            thread::spawn(move || stop.end_the_command_at(deadline, command));
        }
    }

    pub fn forget_the_shell(&self) {
        self.watched().running = None;
        self.command_ended.notify_all();
    }

    fn end_the_command_at(&self, deadline: Instant, command: u64) {
        let mut watched = self.watched();
        while let Some(shell) = watched.running
            && watched.last_command == command
            && !watched.requested
        {
            let time_left = deadline.saturating_duration_since(Instant::now());
            if time_left.is_zero() {
                watched.time_is_up = true;
                end_process_tree(shell);
                return;
            }
            watched = self
                .command_ended
                .wait_timeout(watched, time_left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    fn watched(&self) -> MutexGuard<'_, WatchedShell> {
        self.watched.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
