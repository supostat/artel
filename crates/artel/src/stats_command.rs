use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum StatsCommand {
    #[command(about = "Gate statistics of every agent in every role")]
    Gates {
        #[arg(long, value_name = "NAME", help = "Only the tasks of this project")]
        project: Option<String>,
    },
}
