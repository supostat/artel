use std::ffi::OsString;
use std::path::{Path, PathBuf};

use artel_proto::TaskAddress;
use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum HiddenCommand {
    #[command(
        hide = true,
        about = "Serve the harness tools of one session to its agent over MCP on stdio"
    )]
    HarnessTools {
        #[arg(long, value_name = "FILE")]
        socket: PathBuf,
    },
    #[command(
        hide = true,
        about = "Start an agent, wait for its end and end the processes it leaves behind"
    )]
    AgentKeeper {
        #[arg(long, help = "This keeper has replaced the one that arteld started")]
        replaced: bool,
        #[arg(value_name = "DIRECTORY")]
        notes: PathBuf,
        #[arg(value_name = "TASK")]
        task: TaskAddress,
        #[arg(value_name = "AGENT")]
        agent: String,
        #[arg(value_name = "PROGRAM")]
        program: OsString,
        #[arg(value_name = "ARGUMENT")]
        arguments: Vec<OsString>,
    },
}

impl HiddenCommand {
    pub fn arguments_of_harness_tools(socket: &str) -> Vec<String> {
        vec![
            "harness-tools".to_owned(),
            "--socket".to_owned(),
            socket.to_owned(),
        ]
    }

    pub fn arguments_before_the_agent_to_keep() -> Vec<String> {
        vec!["agent-keeper".to_owned(), "--".to_owned()]
    }

    pub fn arguments_of_the_replacement(
        notes: &Path,
        task: &TaskAddress,
        agent: &str,
        program: &OsString,
        arguments: &[OsString],
    ) -> Vec<OsString> {
        ["agent-keeper", "--replaced", "--"]
            .into_iter()
            .map(OsString::from)
            .chain([
                notes.as_os_str().to_owned(),
                task.to_string().into(),
                agent.into(),
                program.clone(),
            ])
            .chain(arguments.iter().cloned())
            .collect()
    }
}
