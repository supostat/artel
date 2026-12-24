use artel_proto::StepMode;
use clap::ValueEnum;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ModeArgument {
    #[value(help = "Only your messages start a turn")]
    Dialog,
    #[value(help = "The harness starts the turns and waits for the ready signal")]
    Auto,
}

impl From<ModeArgument> for StepMode {
    fn from(mode: ModeArgument) -> Self {
        match mode {
            ModeArgument::Dialog => Self::Dialog,
            ModeArgument::Auto => Self::Auto,
        }
    }
}
