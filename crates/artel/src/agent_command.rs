use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum AgentCommand {
    #[command(about = "List the described agents and their last known capabilities")]
    List,
}
