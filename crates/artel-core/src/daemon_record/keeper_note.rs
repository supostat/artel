use artel_proto::TaskAddress;
use jiff::Timestamp;
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeeperNote {
    pub pid: u32,
    pub started_at: Timestamp,
    pub task: TaskAddress,
    pub agent: String,
}

impl KeeperNote {
    pub(super) fn written_in(content: &[u8]) -> Option<Self> {
        let mut fields: Value = serde_json::from_slice(content).ok()?;
        Some(Self {
            pid: serde_json::from_value(fields.get_mut("pid")?.take()).ok()?,
            started_at: serde_json::from_value(fields.get_mut("started_at")?.take()).ok()?,
            task: serde_json::from_value(fields.get_mut("task")?.take()).ok()?,
            agent: serde_json::from_value(fields.get_mut("agent")?.take()).ok()?,
        })
    }

    pub(super) fn as_written(&self) -> String {
        let Self {
            pid,
            started_at,
            task,
            agent,
        } = self;
        let fields = json!({
            "pid": pid,
            "started_at": started_at,
            "task": task,
            "agent": agent,
        });
        format!("{fields}\n")
    }

    pub(super) fn name_of_the_file(&self) -> String {
        format!("{}-{}", self.pid, self.started_at.as_second())
    }
}
