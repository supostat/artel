use artel_proto::TaskAddress;
use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum WorktreeCommand {
    #[command(about = "List the working copies of a project")]
    List {
        #[arg(help = "Name of the project")]
        project: String,
    },
    #[command(about = "Remove the working copy of a closed task, its branch stays")]
    Remove {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
        #[arg(long, help = "Remove the copy even with uncommitted changes in it")]
        discard_changes: bool,
    },
}
