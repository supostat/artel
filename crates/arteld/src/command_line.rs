use std::path::PathBuf;

use clap::Parser;

use crate::hidden_command::HiddenCommand;

#[derive(Debug, Parser)]
#[command(
    name = "arteld",
    version,
    about = "Daemon of Artel",
    disable_help_subcommand = true
)]
pub struct CommandLine {
    #[arg(
        long,
        value_name = "DIRECTORY",
        help = "Directory of the shared config.toml [default: ~/.config/artel]"
    )]
    pub config_dir: Option<PathBuf>,
    #[command(subcommand)]
    pub hidden_command: Option<HiddenCommand>,
}
