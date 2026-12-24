use std::path::PathBuf;

use clap::Parser;

#[derive(Debug, Parser)]
#[command(name = "arteld", version, about = "Daemon of Artel")]
pub struct CommandLine {
    #[arg(
        long,
        value_name = "DIRECTORY",
        help = "Directory of the shared config.toml [default: ~/.config/artel]"
    )]
    pub config_dir: Option<PathBuf>,
}
