use std::path::PathBuf;

use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum ProjectCommand {
    #[command(about = "Register a git repository as a project")]
    Add {
        #[arg(help = "Name of the project")]
        name: String,
        #[arg(help = "Root of the git repository")]
        path: PathBuf,
    },
    #[command(about = "List the registered projects")]
    List,
}
