use clap::Subcommand;

use crate::agent_command::AgentCommand;
use crate::project_command::ProjectCommand;

#[derive(Debug, Subcommand)]
pub enum Command {
    #[command(subcommand, about = "Projects the daemon works on")]
    Project(ProjectCommand),
    #[command(subcommand, about = "Agents of the shared config")]
    Agent(AgentCommand),
    #[command(about = "Print the events of the journals")]
    Feed {
        #[arg(long, value_name = "NAME", help = "Only the events of this project")]
        project: Option<String>,
        #[arg(
            long,
            value_name = "EVENT",
            requires = "project",
            help = "Only the events after the event with this number"
        )]
        after: Option<u64>,
        #[arg(long, help = "Keep printing new events until interrupted")]
        follow: bool,
    },
}
