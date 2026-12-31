mod accepted_journal;
mod accepted_on_record;
mod agent_session;
mod agents_told_by_notes;
mod answer_refusal;
mod branch_for_the_copy;
mod branch_point;
mod branch_sync_watch;
mod capabilities_of_agents;
mod changes_of_the_copy;
mod checked_step;
mod command_line;
mod command_list_run;
mod command_purpose;
mod command_time_limit;
mod commands_to_run;
mod condition_record;
mod connected_client;
mod connection;
mod continued_work;
mod copies_of_the_check;
mod copies_under_check;
mod copy_preparation;
mod copy_removal;
mod copy_script_run;
mod copy_term_watch;
mod daemon;
mod daemon_error;
mod daemon_lock;
mod dated_copy;
mod earlier_daemon;
mod earlier_session;
mod earlier_task;
mod empty_private_folder;
mod expired_copy;
mod feed_scope;
mod finished_command;
mod finished_copy_script;
mod finished_step;
mod foreign_finding;
mod hidden_command;
mod journal_finding;
mod keepers_of_the_earlier_daemon;
mod launch_owner_on_record;
mod led_readiness_check;
mod lines_taken_without_a_check;
mod lowered_priority;
mod measured_run;
mod names_of_unknown_processes;
mod new_work;
mod open_files_question;
mod open_journal_question;
mod open_processes_question;
mod operator_server;
mod operator_socket;
mod place_of_the_refusal;
mod printed_test_count;
mod process_on_record;
mod processes_named_without_a_check;
mod processes_of_the_earlier_daemon;
mod project_repository;
mod provider_pause;
mod readiness_check;
mod readiness_cleanup;
mod readiness_history;
mod readiness_progress;
mod readiness_runs;
mod readiness_stop;
mod reasons_by_agent;
mod recorded_closing;
mod recorded_files_question;
mod recorded_readiness_report;
mod refused_client;
mod removal_by_term;
mod run_results;
mod saved_checkpoint;
mod session_briefing;
mod session_command;
mod session_engagement;
mod session_request;
mod session_thread;
mod settings_at_the_start;
mod settings_history;
mod shared_config_file;
mod shell_command_run;
mod shell_result;
mod shell_stop;
mod step_summary;
mod stop_signals;
mod survivor;
mod taken_down_copy;
mod task_history;
mod task_run;
mod teardown_end;
mod time_left;
mod traces_of_the_earlier_daemon;
mod unfinished_readiness_check;
mod unfinished_sync;
mod unverified_journal;
mod what_was_accepted;
mod work_report;

use std::path::PathBuf;
use std::process::ExitCode;

use artel_agents::AgentKeeper;
use artel_agents::harness_tools::ToolBridge;
use artel_core::daemon_record::KeeperNotes;
use artel_core::settings::DEFAULT_CONFIG_DIRECTORY_IN_HOME;
use clap::Parser;
use tokio::sync::mpsc;

use command_line::CommandLine;
use daemon::Daemon;
use daemon_error::DaemonError;
use hidden_command::HiddenCommand;
use lowered_priority::LoweredPriority;
use operator_socket::OperatorSocket;
use stop_signals::StopSignals;

fn main() -> ExitCode {
    let command_line = CommandLine::parse();
    let outcome = match command_line.hidden_command {
        Some(HiddenCommand::AgentKeeper {
            replaced,
            notes,
            task,
            agent,
            program,
            arguments,
        }) => {
            return AgentKeeper {
                arguments_of_the_replacement: (!replaced).then(|| {
                    HiddenCommand::arguments_of_the_replacement(
                        &notes, &task, &agent, &program, &arguments,
                    )
                }),
                notes: KeeperNotes::in_directory(notes),
                task,
                agent,
                program,
                arguments,
            }
            .keep();
        }
        Some(HiddenCommand::HarnessTools { socket }) => serve_harness_tools(socket),
        None => LoweredPriority::of_this_process_and_everything_it_starts().and_then(
            |lowered_priority| serve_until_stopped(command_line.config_dir, &lowered_priority),
        ),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("arteld: {error}");
            ExitCode::FAILURE
        }
    }
}

#[tokio::main]
async fn serve_harness_tools(socket: PathBuf) -> Result<(), DaemonError> {
    Ok(ToolBridge::serve_on_stdio(socket).await?)
}

#[tokio::main]
async fn serve_until_stopped(
    config_directory: Option<PathBuf>,
    lowered_priority: &LoweredPriority,
) -> Result<(), DaemonError> {
    let home_directory = PathBuf::from(std::env::var_os("HOME").ok_or(DaemonError::HomeNotSet)?);
    let config_directory =
        config_directory.unwrap_or_else(|| home_directory.join(DEFAULT_CONFIG_DIRECTORY_IN_HOME));
    let stop_signals = StopSignals::listen()?;
    let (reports, received_reports) = mpsc::unbounded_channel();
    let (readiness_progress, received_readiness_progress) = mpsc::unbounded_channel();
    let daemon = Daemon::start(
        &config_directory,
        &home_directory,
        lowered_priority,
        reports,
        readiness_progress,
    )?;
    let socket = OperatorSocket::bind(daemon.operator_socket())?;
    operator_server::serve(
        socket,
        daemon,
        received_reports,
        received_readiness_progress,
        stop_signals,
    )
    .await;
    Ok(())
}
