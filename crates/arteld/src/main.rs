mod capabilities_of_agents;
mod command_line;
mod connection;
mod daemon;
mod daemon_error;
mod daemon_lock;
mod feed_scope;
mod operator_server;
mod operator_socket;
mod project_repository;
mod shared_config_file;
mod stop_signals;

use std::path::PathBuf;
use std::process::ExitCode;

use artel_core::settings::DEFAULT_CONFIG_DIRECTORY_IN_HOME;
use clap::Parser;

use command_line::CommandLine;
use daemon::Daemon;
use daemon_error::DaemonError;
use operator_socket::OperatorSocket;
use stop_signals::StopSignals;

#[tokio::main]
async fn main() -> ExitCode {
    match serve_until_stopped(CommandLine::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("arteld: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn serve_until_stopped(command_line: CommandLine) -> Result<(), DaemonError> {
    let home_directory = PathBuf::from(std::env::var_os("HOME").ok_or(DaemonError::HomeNotSet)?);
    let config_directory = command_line
        .config_dir
        .unwrap_or_else(|| home_directory.join(DEFAULT_CONFIG_DIRECTORY_IN_HOME));
    let stop_signals = StopSignals::listen()?;
    let daemon = Daemon::start(&config_directory, &home_directory)?;
    let socket = OperatorSocket::bind(daemon.operator_socket())?;
    operator_server::serve(socket, daemon, stop_signals).await;
    Ok(())
}
