use artel_proto::{BodyReference, SyncMethod};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedSync {
    pub branch_of_the_task: String,
    pub method: SyncMethod,
    pub main_commit: String,
    pub conflicting_files: Vec<String>,
    pub timed_out: bool,
    pub output: Option<BodyReference>,
}

impl FailedSync {
    pub fn command(&self) -> String {
        let git_command = match self.method {
            SyncMethod::Rebase => "rebase",
            SyncMethod::Merge => "merge",
        };
        format!("git {git_command} {}", self.main_commit)
    }

    pub fn failure(&self) -> String {
        let command = self.command();
        if self.timed_out {
            return format!("`{command}` was stopped because it ran longer than its time limit");
        }
        if self.conflicting_files.is_empty() {
            return format!("`{command}` failed");
        }
        format!("`{command}` stopped on a conflict")
    }
}
