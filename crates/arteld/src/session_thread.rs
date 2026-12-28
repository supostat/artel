use std::thread::JoinHandle;

use artel_proto::TaskAddress;
use tokio::sync::mpsc::{self, UnboundedSender};

use crate::agent_session::engage_and_serve_on_its_own_thread;
use crate::session_command::SessionCommand;
use crate::session_request::SessionRequest;
use crate::work_report::WorkReport;

pub struct SessionThread {
    commands: Option<UnboundedSender<SessionCommand>>,
    thread: Option<JoinHandle<()>>,
}

impl SessionThread {
    pub fn started(
        request: SessionRequest,
        task: TaskAddress,
        serial: u64,
        reports: UnboundedSender<WorkReport>,
    ) -> Self {
        let (commands, received_commands) = mpsc::unbounded_channel();
        Self {
            commands: Some(commands),
            thread: Some(engage_and_serve_on_its_own_thread(
                request,
                task,
                serial,
                received_commands,
                reports,
            )),
        }
    }

    pub fn is_reached(&self, command: SessionCommand) -> bool {
        self.commands
            .as_ref()
            .is_some_and(|commands| commands.send(command).is_ok())
    }
}

impl Drop for SessionThread {
    fn drop(&mut self) {
        drop(self.commands.take());
        if let Some(thread) = self.thread.take() {
            let _a_panicked_thread_has_ended_too = thread.join();
        }
    }
}
