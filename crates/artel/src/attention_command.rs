use artel_proto::TaskAddress;
use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub enum AttentionCommand {
    #[command(about = "List what waits for you in every project")]
    List,
    #[command(about = "Answer an item of the attention queue")]
    Answer {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
        #[arg(
            value_name = "ITEM",
            help = "Number of the item: the event that raised it"
        )]
        attention: u64,
        #[command(flatten)]
        answer: AnswerArguments,
    },
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
pub struct AnswerArguments {
    #[arg(long, value_name = "ID", help = "One of the options of the item")]
    pub option: Option<String>,
    #[arg(long, value_name = "TEXT", help = "An answer in your own words")]
    pub text: Option<String>,
}
