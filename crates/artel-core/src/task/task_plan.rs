use artel_proto::{AcceptedWork, SyncPolicy, TaskFinish, TaskStep};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TaskPlan {
    pub(super) title: String,
    pub(super) steps: Vec<TaskStep>,
    pub(super) protected_paths: Vec<String>,
    pub(super) base_gate_commands: Vec<String>,
    pub(super) test_count_command: Option<String>,
    pub(super) finish: Option<TaskFinish>,
    pub(super) sync: Option<SyncPolicy>,
    pub(super) accepted_work: Option<AcceptedWork>,
    pub(super) has_a_stack_state: bool,
}
