use clap::Args;

#[derive(Debug, Args)]
#[group(multiple = false)]
pub struct CheckArguments {
    #[arg(long, help = "Print the last report and start nothing")]
    pub last: bool,
    #[arg(long, help = "Print the draft of config.toml from the last report")]
    pub draft: bool,
}
