use std::env;
use std::path::Path;
use std::process::Stdio;

use artel_core::environment::ListedEnvironment;
use artel_core::settings::AcpAgent;
use artel_proto::VARIABLE_WITH_THE_NAME_OF_THE_AGENT;
use jiff::Timestamp;
use rustix::process::Pid;
use tokio::process::{ChildStdin, ChildStdout, Command};

use super::process_group::ProcessGroup;
use super::process_start_time::start_time_of_process;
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
        variables_named_by_the_project: &[String],
        directory: &Path,
        push_guard: &PushGuard,
    ) -> Result<Self, AgentProcessError> {
        let environment =
            ListedEnvironment::of_agent(agent, variables_named_by_the_project, |name| {
                env::var_os(name)
            });
        let not_started = |source| AgentProcessError::NotStarted {
            program: agent.program().to_owned(),
            source,
        };
        let mut child = Command::new(agent.program())
            .args(agent.arguments())
            .current_dir(directory)
            .env_clear()
            .envs(environment.variables())
            .envs(push_guard.environment())
            .env(VARIABLE_WITH_THE_NAME_OF_THE_AGENT, agent.name())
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
        match start_time_of_process(pid) {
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
