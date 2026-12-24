use std::path::PathBuf;

use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum HiddenCommand {
    #[command(
        hide = true,
        about = "Serve the harness tools of one session to its agent over MCP on stdio"
    )]
    HarnessTools {
        #[arg(long, value_name = "FILE")]
        socket: PathBuf,
    },
}

impl HiddenCommand {
    pub fn arguments_of_harness_tools(socket: &str) -> Vec<String> {
        vec![
            "harness-tools".to_owned(),
            "--socket".to_owned(),
            socket.to_owned(),
        ]
    }
}
