use std::path::PathBuf;

use clap::Parser;

use crate::command::Command;

#[derive(Debug, Parser)]
#[command(name = "artel", version, about = "Console operator of Artel")]
pub struct CommandLine {
    #[arg(
        long,
        global = true,
        value_name = "DIRECTORY",
        help = "Directory of the shared config.toml [default: ~/.config/artel]"
    )]
    pub config_dir: Option<PathBuf>,
    #[command(subcommand)]
    pub command: Command,
}
