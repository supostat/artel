use std::path::PathBuf;
use std::process::ExitCode;

use artel_fake_agent::{Scenario, ScenarioState, ScriptedAgent};
use clap::Parser;

const REFUSED_TO_START: u8 = 2;

#[derive(Parser)]
#[command(about = "Scripted ACP agent for the tests of Artel")]
struct Arguments {
    #[arg(long)]
    scenario: PathBuf,
    #[arg(long)]
    state: PathBuf,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let arguments = Arguments::parse();
    let scenario = match Scenario::read(&arguments.scenario) {
        Ok(scenario) => scenario,
        Err(refusal) => {
            eprintln!("scenario {}: {refusal}", arguments.scenario.display());
            return ExitCode::from(REFUSED_TO_START);
        }
    };
    let state = match ScenarioState::open(&arguments.state) {
        Ok(state) => state,
        Err(refusal) => {
            eprintln!("state directory {}: {refusal}", arguments.state.display());
            return ExitCode::from(REFUSED_TO_START);
        }
    };
    match ScriptedAgent::new(scenario, state).serve_on_stdio().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("connection failed: {failure}");
            ExitCode::FAILURE
        }
    }
}
