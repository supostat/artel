use std::io;
use std::process::{Child, Command};

use artel_agents::start_time_of_process;
use artel_proto::{SyncMethod, TaskAddress};
use artel_worktree::ScriptWatch;
use tokio::sync::mpsc::UnboundedSender;

use crate::copy_script_run::CopyScriptWatch;
use crate::work_report::{WorkNews, WorkReport};

pub struct BranchSyncWatch {
    pub git: CopyScriptWatch,
    pub task: TaskAddress,
    pub method: SyncMethod,
    pub main_commit: String,
    pub after_event: u64,
    pub reports: UnboundedSender<WorkReport>,
}

impl ScriptWatch for BranchSyncWatch {
    fn stop_is_requested(&self) -> bool {
        self.git.stop_is_requested()
    }

    fn time_is_up(&self) -> bool {
        self.git.time_is_up()
    }

    fn start_command(&self, command: Command) -> io::Result<Child> {
        let running_git = self.git.launch(command)?;
        let pid = running_git.id();
        let _daemon_may_be_stopping = self.reports.send(WorkReport {
            task: self.task.clone(),
            news: WorkNews::BranchSyncStarted {
                method: self.method,
                main_commit: self.main_commit.clone(),
                after_event: self.after_event,
                pid,
                started_at: start_time_of_process(pid),
            },
        });
        self.git.watch(pid);
        Ok(running_git)
    }

    fn command_ended(&self) {
        self.git.command_ended();
    }
}
