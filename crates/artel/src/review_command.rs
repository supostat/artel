use artel_proto::TaskAddress;
use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum ReviewCommand {
    #[command(
        about = "Add a remark to the step under review or to a closed task that is to be reopened"
    )]
    Remark {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
        #[arg(help = "Text of the remark")]
        text: String,
        #[arg(long, value_name = "PATH", help = "File the remark is about")]
        file: Option<String>,
        #[arg(
            long,
            value_name = "LINE",
            requires = "file",
            help = "Line of that file"
        )]
        line: Option<u32>,
    },
    #[command(about = "Approve the step under review")]
    Approve {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
    },
    #[command(about = "Reject the step under review: the task returns with the remarks")]
    Reject {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
    },
}
