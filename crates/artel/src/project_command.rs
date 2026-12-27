use std::path::PathBuf;

use clap::Subcommand;

use crate::check_arguments::CheckArguments;

#[derive(Debug, Subcommand)]
pub enum ProjectCommand {
    #[command(about = "Register a git repository as a project and check its readiness")]
    Add {
        #[arg(help = "Name of the project")]
        name: String,
        #[arg(help = "Root of the git repository")]
        path: PathBuf,
        #[arg(long, help = "Register the project without the readiness check")]
        no_check: bool,
    },
    #[command(about = "List the registered projects")]
    List,
    #[command(
        about = "Check whether the repository is ready for agents",
        after_help = "Exit codes: 0 no problems, 3 problems are found, 1 there is no report."
    )]
    Check {
        #[arg(help = "Name of the project")]
        project: String,
        #[command(flatten)]
        arguments: CheckArguments,
    },
}
