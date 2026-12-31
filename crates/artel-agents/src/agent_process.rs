use std::env;
use std::path::Path;
use std::process::Stdio;

use artel_core::daemon_record::KeeperNote;
use artel_core::environment::ListedEnvironment;
use artel_core::settings::AcpAgent;
use artel_proto::{TaskAddress, VARIABLE_WITH_THE_NAME_OF_THE_AGENT};
use jiff::Timestamp;
use rustix::process::Pid;
use tokio::process::{ChildStdin, ChildStdout, Command};

use super::end_of_the_keeper::EndOfTheKeeper;
use super::noted_keeper::NotedKeeper;
use super::process_group::ProcessGroup;
use super::process_start_time::start_time_of_process;
use super::stopped_group::StoppedGroup;
use super::{AgentProcessError, KeeperCommand, LaunchOwner, LaunchedProcesses, PushGuard};

pub struct AgentProcess {
    pub(crate) pid: u32,
    pub(crate) started_at: Timestamp,
    pub(crate) group: ProcessGroup,
    pub(crate) to_agent: ChildStdin,
    pub(crate) from_agent: ChildStdout,
}

impl AgentProcess {
    pub async fn start(
        keeper: &KeeperCommand,
        launched_processes: &LaunchedProcesses,
        task: &TaskAddress,
        agent: &AcpAgent,
        variables_named_by_the_project: &[String],
        directory: &Path,
        push_guard: &PushGuard,
    ) -> Result<Self, AgentProcessError> {
        let environment =
            ListedEnvironment::of_agent(agent, variables_named_by_the_project, env::vars_os());
        let not_started = |source| AgentProcessError::NotStarted {
            program: keeper.program.display().to_string(),
            source,
        };
        let mut command = Command::new(&keeper.program);
        command
            .args(&keeper.arguments)
            .arg(keeper.notes.directory())
            .arg(task.to_string())
            .arg(agent.name())
            .arg(agent.program())
            .args(agent.arguments())
            .current_dir(directory)
            .env_clear()
            .envs(environment.variables())
            .envs(push_guard.environment())
            .env(VARIABLE_WITH_THE_NAME_OF_THE_AGENT, agent.name())
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = launched_processes
            .launcher_for(LaunchOwner::AgentOfTheTask {
                task: task.clone(),
                agent: agent.name().to_owned(),
            })
            .launch(command)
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
        let started_at = start_time_of_process(pid);
        let noted_keeper = started_at.map(|started_at| NotedKeeper {
            note: KeeperNote {
                pid,
                started_at,
                task: task.clone(),
                agent: agent.name().to_owned(),
            },
            notes: keeper.notes.clone(),
            lost_keepers: keeper.lost_keepers.clone(),
        });
        let group = ProcessGroup::led_by(leader, child, stderr, noted_keeper);
        match started_at {
            Some(started_at) => Ok(Self {
                pid,
                started_at,
                group,
                to_agent,
                from_agent,
            }),
            None => {
                let StoppedGroup {
                    printed,
                    end_of_the_keeper,
                } = group.stop().await;
                Err(match end_of_the_keeper {
                    EndOfTheKeeper::GaveUp => AgentProcessError::KeeperGaveUp { reason: printed },
                    EndOfTheKeeper::Ordinary | EndOfTheKeeper::Lost => {
                        AgentProcessError::StartTimeUnknown { pid, printed }
                    }
                })
            }
        }
    }
}
