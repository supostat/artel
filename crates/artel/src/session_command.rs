use artel_proto::TaskAddress;
use clap::Subcommand;

use crate::mode_argument::ModeArgument;

#[derive(Debug, Subcommand)]
pub enum SessionCommand {
    #[command(about = "Send a message to the agent of the task")]
    Send {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
        #[arg(help = "Text of the message")]
        text: String,
        #[arg(
            long,
            help = "Stop the running turn and deliver the message at once, not after the turn"
        )]
        now: bool,
    },
    #[command(about = "Switch the current step between dialog and auto")]
    SetMode {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
        #[arg(value_enum, help = "Who starts the turns of the step")]
        mode: ModeArgument,
    },
}
