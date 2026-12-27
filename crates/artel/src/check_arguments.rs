use clap::Args;

#[derive(Debug, Args)]
#[group(multiple = false)]
pub struct CheckArguments {
    #[arg(long, help = "Print the last report and start nothing")]
    pub last: bool,
    #[arg(long, help = "Print the draft of config.toml from the last report")]
    pub draft: bool,
    #[arg(
        long,
        help = "End the check that runs, tear down its working copies and remove them"
    )]
    pub stop: bool,
}
