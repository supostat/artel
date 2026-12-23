use std::path::Path;
use std::process::Stdio;

use artel_core::settings::AcpAgent;
use jiff::Timestamp;
use rustix::process::Pid;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
use tokio::process::{ChildStdin, ChildStdout, Command};

use super::process_group::ProcessGroup;
use super::{AgentProcessError, PushGuard};

const OWN_PROCESS_GROUP: i32 = 0;

pub struct AgentProcess {
    pub(crate) pid: u32,
    pub(crate) started_at: Timestamp,
    pub(crate) group: ProcessGroup,
    pub(crate) to_agent: ChildStdin,
    pub(crate) from_agent: ChildStdout,
}

impl AgentProcess {
    pub async fn start(
        agent: &AcpAgent,
        directory: &Path,
        push_guard: &PushGuard,
    ) -> Result<Self, AgentProcessError> {
        let variables_named_by_the_agent = agent
            .environment_variables()
            .iter()
            .filter_map(|name| std::env::var_os(name).map(|value| (name.clone(), value)));
        let not_started = |source| AgentProcessError::NotStarted {
            program: agent.program().to_owned(),
            source,
        };
        let mut child = Command::new(agent.program())
            .args(agent.arguments())
            .current_dir(directory)
            .env_clear()
            .envs(variables_named_by_the_agent)
            .envs(push_guard.environment())
            .process_group(OWN_PROCESS_GROUP)
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(not_started)?;
        let (Some(pid), Some(to_agent), Some(from_agent), Some(stderr)) = (
            child.id(),
            child.stdin.take(),
            child.stdout.take(),
            child.stderr.take(),
        ) else {
            return Err(not_started(std::io::Error::other(
                "the process has no pid or no piped streams",
            )));
        };
        let Some(leader) = i32::try_from(pid).ok().and_then(Pid::from_raw) else {
            return Err(not_started(std::io::Error::other(format!(
                "pid {pid} does not name a process group"
            ))));
        };
        let group = ProcessGroup::led_by(leader, child, stderr);
        match start_time_of(pid) {
            Some(started_at) => Ok(Self {
                pid,
                started_at,
                group,
                to_agent,
                from_agent,
            }),
            None => Err(AgentProcessError::StartTimeUnknown {
                pid,
                printed: group.stop().await,
            }),
        }
    }
}

fn start_time_of(pid: u32) -> Option<Timestamp> {
    let pid = sysinfo::Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        false,
        ProcessRefreshKind::nothing(),
    );
    let seconds_since_the_epoch = i64::try_from(system.process(pid)?.start_time()).ok()?;
    Timestamp::from_second(seconds_since_the_epoch).ok()
}
