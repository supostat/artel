use artel_proto::TaskAddress;
use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum QueueCommand {
    #[command(about = "List the messages of a task that are not sent yet")]
    List {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
    },
    #[command(about = "Replace the text of a message that is not sent yet")]
    Edit {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
        #[arg(value_name = "MESSAGE", help = "Number of the message")]
        message: u64,
        #[arg(help = "New text of the message")]
        text: String,
    },
    #[command(about = "Remove a message that is not sent yet")]
    Remove {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
        #[arg(value_name = "MESSAGE", help = "Number of the message")]
        message: u64,
    },
}
