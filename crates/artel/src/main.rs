mod agent_command;
mod attention_command;
mod attention_lines;
mod check_arguments;
mod check_progress_line;
mod command;
mod command_line;
mod console_error;
mod copy_line;
mod data_directory_of_arteld;
mod duration_text;
mod feed_line;
mod gate_tally_line;
mod message_lines;
mod mode_argument;
mod point_line;
mod project_command;
mod project_operations;
mod queue_command;
mod readiness_lines;
mod repeatability_lines;
mod review_command;
mod session_command;
mod stats_command;
mod task_command;
mod task_lines;
mod wire_name;
mod worktree_command;

use std::collections::BTreeMap;
use std::fs;
use std::io::{Write, stdout};
use std::path::{self, PathBuf};
use std::process::ExitCode;

use artel_core::data_directory::DataDirectory;
use artel_core::settings::DEFAULT_CONFIG_DIRECTORY_IN_HOME;
use artel_proto::{
    AgentReach, AnsweredAttention, ChosenAnswer, ListedAgent, ListedMessage, MessageDelivery,
    OperatorClient, RestorePoint, ReviewRemark, VARIABLE_WITH_THE_NAME_OF_THE_AGENT,
};
use clap::Parser;

use agent_command::AgentCommand;
use attention_command::{AnswerArguments, AttentionCommand};
use attention_lines::attention_lines;
use command::Command;
use command_line::CommandLine;
use console_error::ConsoleError;
use copy_line::copy_line;
use data_directory_of_arteld::DataDirectoryOfArteld;
use feed_line::feed_line;
use gate_tally_line::gate_tally_line;
use message_lines::message_lines;
use project_operations::run_project_command;
use queue_command::QueueCommand;
use review_command::ReviewCommand;
use session_command::SessionCommand;
use stats_command::StatsCommand;
use task_command::{RestorePointArguments, TaskCommand};
use task_lines::{listed_task_line, restoration_lines, shown_task_lines};
use worktree_command::WorktreeCommand;

fn main() -> ExitCode {
    let command_line = CommandLine::parse();
    let outcome = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .build()
        .map_err(|source| ConsoleError::RuntimeNotStarted { source })
        .and_then(|runtime| runtime.block_on(run(command_line)));
    match outcome {
        Ok(exit_code) => exit_code,
        Err(error) => {
            eprintln!("artel: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run(command_line: CommandLine) -> Result<ExitCode, ConsoleError> {
    if let Some(agent) = std::env::var_os(VARIABLE_WITH_THE_NAME_OF_THE_AGENT) {
        return Err(ConsoleError::StartedByAnAgent {
            agent: agent.to_string_lossy().into_owned(),
        });
    }
    let home_directory = PathBuf::from(std::env::var_os("HOME").ok_or(ConsoleError::HomeNotSet)?);
    let config_directory = command_line
        .config_dir
        .unwrap_or_else(|| home_directory.join(DEFAULT_CONFIG_DIRECTORY_IN_HOME));
    let DataDirectoryOfArteld { path, warning } =
        DataDirectoryOfArteld::find(&config_directory, &home_directory)?;
    if let Some(warning) = warning {
        eprintln!("artel: warning: {warning}");
    }
    let operator_socket = DataDirectory::at(path).operator_socket();
    let client = OperatorClient::connect(&operator_socket).await?;
    match command_line.command {
        Command::Project(project_command) => {
            return run_project_command(client, project_command).await;
        }
        Command::Agent(AgentCommand::List) => list_agents(client).await,
        Command::Task(task_command) => run_task_command(client, task_command).await,
        Command::Attention(attention_command) => {
            run_attention_command(client, attention_command).await
        }
        Command::Review(review_command) => run_review_command(client, review_command).await,
        Command::Session(session_command) => run_session_command(client, session_command).await,
        Command::Queue(queue_command) => run_queue_command(client, queue_command).await,
        Command::Stats(StatsCommand::Gates { project }) => {
            print_gate_statistics(client, project).await
        }
        Command::Worktree(worktree_command) => run_worktree_command(client, worktree_command).await,
        Command::Feed {
            project,
            after,
            follow,
        } => print_feed(client, project, after, follow).await,
    }?;
    Ok(ExitCode::SUCCESS)
}

async fn list_agents(mut client: OperatorClient) -> Result<(), ConsoleError> {
    for agent in client.list_agents().await? {
        print_line(&agent_line(&agent))?;
    }
    Ok(())
}

async fn run_task_command(
    mut client: OperatorClient,
    task_command: TaskCommand,
) -> Result<(), ConsoleError> {
    let changed_task = match task_command {
        TaskCommand::Create {
            project,
            workflow,
            title,
            branch,
        } => {
            client
                .create_task(&project, &workflow, &title, branch.as_deref())
                .await?
        }
        TaskCommand::Reopen {
            task,
            workflow,
            discard_changes,
        } => {
            client
                .reopen_task(&task, workflow.as_deref(), discard_changes)
                .await?
        }
        TaskCommand::List { project } => {
            for task in client.list_tasks(project).await? {
                print_line(&listed_task_line(&task)?)?;
            }
            return Ok(());
        }
        TaskCommand::Show { task } => {
            for line in shown_task_lines(&client.show_task(&task).await?)? {
                print_line(&line)?;
            }
            return Ok(());
        }
        TaskCommand::Stop { task } => client.stop_task(&task).await?,
        TaskCommand::Abandon { task } => client.abandon_task(&task).await?,
        TaskCommand::SignalReady { task } => client.signal_ready(&task).await?,
        TaskCommand::Skip { task } => client.skip_step(&task).await?,
        TaskCommand::Return { task, step, remark } => {
            client
                .return_to_step(&task, &step, remark.as_deref())
                .await?
        }
        TaskCommand::Pause { task } => client.pause_task(&task).await?,
        TaskCommand::Resume { task } => client.resume_task(&task).await?,
        TaskCommand::Steps { task, from: None } => {
            write!(stdout(), "{}", client.print_steps(&task).await?)?;
            return Ok(());
        }
        TaskCommand::Steps {
            task,
            from: Some(file),
        } => {
            let unreadable = |source| ConsoleError::StepPlanFile {
                path: file.clone(),
                source,
            };
            let plan = fs::read_to_string(&file).map_err(unreadable)?;
            let file_from_the_root = path::absolute(&file).map_err(unreadable)?;
            client
                .change_steps(&task, &file_from_the_root, &plan)
                .await?
        }
        TaskCommand::Restore { task, point } => {
            let RestorePointArguments {
                before_turn,
                before_restore,
            } = point;
            let Some(restore_point) = before_turn
                .map(RestorePoint::BeforeTurn)
                .or(before_restore.map(RestorePoint::BeforeRestore))
            else {
                return Err(ConsoleError::NoRestorePoint);
            };
            let restoration = client.restore_task(&task, restore_point).await?;
            for line in restoration_lines(&task, &restoration) {
                print_line(&line)?;
            }
            return Ok(());
        }
    };
    print_line(&listed_task_line(&changed_task)?)
}

async fn run_attention_command(
    mut client: OperatorClient,
    attention_command: AttentionCommand,
) -> Result<(), ConsoleError> {
    match attention_command {
        AttentionCommand::List => {
            for attention in client.list_attention().await? {
                for line in attention_lines(&attention)? {
                    print_line(&line)?;
                }
            }
            Ok(())
        }
        AttentionCommand::Answer {
            subject,
            attention,
            answer,
        } => {
            let AnswerArguments { option, text } = answer;
            let Some(chosen_answer) = option
                .map(ChosenAnswer::Option)
                .or(text.map(ChosenAnswer::Text))
            else {
                return Err(ConsoleError::NoAnswer);
            };
            match client
                .answer_attention(subject.clone(), attention, chosen_answer)
                .await?
            {
                AnsweredAttention::AboutATask(answered_task) => {
                    print_line(&listed_task_line(&answered_task)?)
                }
                AnsweredAttention::WithRejectedFiles { rejected } => print_line(&format!(
                    "{subject}\titem {attention}\tanswered\tthe rejected files are kept in {rejected}"
                )),
                AnsweredAttention::Recorded => {
                    print_line(&format!("{subject}\titem {attention}\tanswered"))
                }
            }
        }
    }
}

async fn run_review_command(
    mut client: OperatorClient,
    review_command: ReviewCommand,
) -> Result<(), ConsoleError> {
    let reviewed_task = match review_command {
        ReviewCommand::Remark {
            task,
            text,
            file,
            line,
        } => {
            client
                .add_remark(ReviewRemark {
                    project: task.project,
                    task: task.task,
                    text,
                    file,
                    line,
                })
                .await?
        }
        ReviewCommand::Approve { task } => client.approve_step(&task).await?,
        ReviewCommand::Reject { task } => client.reject_step(&task).await?,
    };
    print_line(&listed_task_line(&reviewed_task)?)
}

async fn run_session_command(
    mut client: OperatorClient,
    session_command: SessionCommand,
) -> Result<(), ConsoleError> {
    match session_command {
        SessionCommand::Send { task, text, now } => {
            let delivery = if now {
                MessageDelivery::Now
            } else {
                MessageDelivery::AfterTurn
            };
            let queued_message = client.send_message(&task, &text, delivery).await?;
            print_messages(&[queued_message])
        }
        SessionCommand::SetMode { task, mode } => {
            let switched_task = client.set_mode(&task, mode.into()).await?;
            print_line(&listed_task_line(&switched_task)?)
        }
    }
}

async fn run_queue_command(
    mut client: OperatorClient,
    queue_command: QueueCommand,
) -> Result<(), ConsoleError> {
    let queue = match queue_command {
        QueueCommand::List { task } => client.list_queue(&task).await?,
        QueueCommand::Edit {
            task,
            message,
            text,
        } => client.edit_message(&task, message, &text).await?,
        QueueCommand::Remove { task, message } => client.remove_message(&task, message).await?,
    };
    print_messages(&queue)
}

async fn print_gate_statistics(
    mut client: OperatorClient,
    only_project: Option<String>,
) -> Result<(), ConsoleError> {
    for tally in client.gate_statistics(only_project).await? {
        print_line(&gate_tally_line(&tally))?;
    }
    Ok(())
}

async fn run_worktree_command(
    mut client: OperatorClient,
    worktree_command: WorktreeCommand,
) -> Result<(), ConsoleError> {
    match worktree_command {
        WorktreeCommand::List { project } => {
            for copy in client.list_copies(&project).await? {
                print_line(&copy_line(&copy)?)?;
            }
            Ok(())
        }
        WorktreeCommand::Remove {
            task,
            discard_changes,
        } => {
            let removed_copy = client.remove_copy(&task, discard_changes).await?;
            print_line(&format!("removed {}", copy_line(&removed_copy)?))
        }
    }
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

fn print_messages(messages: &[ListedMessage]) -> Result<(), ConsoleError> {
    for message in messages {
        for line in message_lines(message)? {
            print_line(&line)?;
        }
    }
    Ok(())
}

fn print_line(line: &str) -> Result<(), ConsoleError> {
    writeln!(stdout(), "{line}")?;
    Ok(())
}
