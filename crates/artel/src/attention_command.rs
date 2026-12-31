use artel_proto::AttentionSubject;
use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub enum AttentionCommand {
    #[command(about = "List what waits for you in every project")]
    List,
    #[command(about = "Answer an item of the attention queue")]
    Answer {
        #[arg(
            value_name = "PROJECT/NUMBER|PROJECT/journal|settings|processes",
            help = "What the item is about: a task, the journal of a project, the settings or \
                    the processes left by agents"
        )]
        subject: AttentionSubject,
        #[arg(
            value_name = "ITEM",
            help = "Number of the item, as `artel attention list` shows it"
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
