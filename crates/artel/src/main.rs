mod agent_command;
mod command;
mod command_line;
mod console_error;
mod feed_line;
mod project_command;

use std::collections::BTreeMap;
use std::fs;
use std::io::{Write, stdout};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use artel_core::data_directory::DataDirectory;
use artel_core::settings::{DEFAULT_CONFIG_DIRECTORY_IN_HOME, SharedSettings};
use artel_proto::{AgentReach, ListedAgent, OperatorClient};
use clap::Parser;

use agent_command::AgentCommand;
use command::Command;
use command_line::CommandLine;
use console_error::ConsoleError;
use feed_line::feed_line;
use project_command::ProjectCommand;

fn main() -> ExitCode {
    let command_line = CommandLine::parse();
    let outcome = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .build()
        .map_err(|source| ConsoleError::RuntimeNotStarted { source })
        .and_then(|runtime| runtime.block_on(run(command_line)));
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("artel: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run(command_line: CommandLine) -> Result<(), ConsoleError> {
    let home_directory = PathBuf::from(std::env::var_os("HOME").ok_or(ConsoleError::HomeNotSet)?);
    let config_directory = command_line
        .config_dir
        .unwrap_or_else(|| home_directory.join(DEFAULT_CONFIG_DIRECTORY_IN_HOME));
    let settings = SharedSettings::load(&config_directory, &home_directory)?;
    let operator_socket = DataDirectory::at(settings.data_directory()).operator_socket();
    let client = OperatorClient::connect(&operator_socket).await?;
    match command_line.command {
        Command::Project(ProjectCommand::Add { name, path }) => {
            add_project(client, &name, &path).await
        }
        Command::Project(ProjectCommand::List) => list_projects(client).await,
        Command::Agent(AgentCommand::List) => list_agents(client).await,
        Command::Feed {
            project,
            after,
            follow,
        } => print_feed(client, project, after, follow).await,
    }
}

async fn add_project(
    mut client: OperatorClient,
    name: &str,
    path: &Path,
) -> Result<(), ConsoleError> {
    let repository = fs::canonicalize(path).map_err(|source| ConsoleError::ProjectPath {
        path: path.to_owned(),
        source,
    })?;
    let registered = client.add_project(name, &repository).await?;
    print_line(&format!(
        "registered {} at {}",
        registered.name,
        registered.path.display()
    ))
}

async fn list_projects(mut client: OperatorClient) -> Result<(), ConsoleError> {
    for project in client.list_projects().await? {
        print_line(&format!("{}\t{}", project.name, project.path.display()))?;
    }
    Ok(())
}

async fn list_agents(mut client: OperatorClient) -> Result<(), ConsoleError> {
    for agent in client.list_agents().await? {
        print_line(&agent_line(&agent))?;
    }
    Ok(())
}

async fn print_feed(
    client: OperatorClient,
    only_project: Option<String>,
    after: Option<u64>,
    follow: bool,
) -> Result<(), ConsoleError> {
    let last_seen_sequence_numbers: BTreeMap<String, u64> =
        only_project.clone().zip(after).into_iter().collect();
    let mut feed = client
        .subscribe(only_project, last_seen_sequence_numbers.clone())
        .await?;
    let mut ends_not_reached_yet: BTreeMap<String, u64> = feed
        .journal_ends_at_subscription()
        .iter()
        .filter(|(project, journal_end)| {
            let last_seen = last_seen_sequence_numbers
                .get(*project)
                .copied()
                .unwrap_or(0);
            **journal_end > last_seen
        })
        .map(|(project, journal_end)| (project.clone(), *journal_end))
        .collect();
    while follow || !ends_not_reached_yet.is_empty() {
        let event = feed.next_event().await?;
        print_line(&feed_line(&event)?)?;
        let reached_the_end = ends_not_reached_yet
            .get(&event.project)
            .is_some_and(|journal_end| event.sequence_number >= *journal_end);
        if reached_the_end {
            ends_not_reached_yet.remove(&event.project);
        }
    }
    Ok(())
}

fn agent_line(agent: &ListedAgent) -> String {
    let mut line = match &agent.reach {
        AgentReach::Acp { command, .. } => format!("{}\tacp\t{}", agent.name, command.join(" ")),
        AgentReach::Model { endpoint, .. } => format!("{}\tmodel\t{endpoint}", agent.name),
    };
    if let Some(model) = &agent.model {
        line.push_str(&format!("\tmodel={model}"));
    }
    match &agent.capabilities {
        Some(capabilities) => line.push_str(&format!(
            "\tload_session={} mcp_http={} mcp_sse={} modes={} (declared {})",
            capabilities.load_session,
            capabilities.mcp_http,
            capabilities.mcp_sse,
            capabilities.modes.join(","),
            capabilities.declared_at
        )),
        None => line.push_str("\tcapabilities not known yet"),
    }
    line
}

fn print_line(line: &str) -> Result<(), ConsoleError> {
    writeln!(stdout(), "{line}")?;
    Ok(())
}
