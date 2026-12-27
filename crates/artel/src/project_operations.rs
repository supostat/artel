use std::collections::BTreeMap;
use std::fs;
use std::io::{Write, stdout};
use std::path::Path;
use std::process::ExitCode;

use artel_proto::{
    EventFeed, EventKind, Occurrence, OperatorClient, PlannedRuns, QuickPoints,
    RunningReadinessCheck,
};

use crate::check_arguments::CheckArguments;
use crate::check_progress_line::check_progress_line;
use crate::console_error::ConsoleError;
use crate::print_line;
use crate::project_command::ProjectCommand;
use crate::readiness_lines::{
    cancellation_text, copy_problem_line, planned_runs_lines, quick_points_lines, run_points_lines,
};

const EXIT_CODE_OF_A_PROBLEM: u8 = 3;

struct FollowedCheck {
    project: String,
    feed: EventFeed,
}

pub async fn run_project_command(
    client: OperatorClient,
    project_command: ProjectCommand,
) -> Result<ExitCode, ConsoleError> {
    match project_command {
        ProjectCommand::Add {
            name,
            path,
            no_check,
        } => {
            add_project(client, &name, &path, no_check).await?;
            Ok(ExitCode::SUCCESS)
        }
        ProjectCommand::List => {
            list_projects(client).await?;
            Ok(ExitCode::SUCCESS)
        }
        ProjectCommand::Check { project, arguments } => {
            let CheckArguments { last, draft, stop } = arguments;
            if stop {
                stop_check(client, &project).await
            } else if draft {
                print_draft(client, &project).await
            } else if last {
                print_last_report(client, &project).await
            } else {
                check_project(client, &project).await
            }
        }
    }
}

async fn add_project(
    mut client: OperatorClient,
    name: &str,
    path: &Path,
    no_check: bool,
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
    ))?;
    if no_check {
        return Ok(());
    }
    if let Err(failure) = show_quick_points_of_the_registered(client, name).await {
        eprintln!("artel: the project is registered, but its readiness is not known: {failure}");
    }
    Ok(())
}

async fn show_quick_points_of_the_registered(
    mut client: OperatorClient,
    project: &str,
) -> Result<(), ConsoleError> {
    let running_check = client.check_project(project).await?;
    let mut followed_check = FollowedCheck::of(client, project, running_check).await?;
    let points = followed_check.quick_points().await?;
    print_lines(&quick_points_lines(project, &points))?;
    let planned_runs = followed_check.planned_runs().await?;
    print_lines(&planned_runs_lines(project, planned_runs.as_ref()))
}

async fn list_projects(mut client: OperatorClient) -> Result<(), ConsoleError> {
    for project in client.list_projects().await? {
        print_line(&format!("{}\t{}", project.name, project.path.display()))?;
    }
    Ok(())
}

async fn check_project(
    mut client: OperatorClient,
    project: &str,
) -> Result<ExitCode, ConsoleError> {
    let running_check = client.check_project(project).await?;
    print_line(&if running_check.was_already_running {
        format!("joined the check of {project} that already runs")
    } else {
        format!("checking {project}")
    })?;
    let mut followed_check = FollowedCheck::of(client, project, running_check).await?;
    let quick_points = followed_check.quick_points().await?;
    print_lines(&quick_points_lines(project, &quick_points))?;
    loop {
        let occurrence = followed_check.next_occurrence().await?;
        if let Some(line) = check_progress_line(&occurrence) {
            print_line(&line)?;
        }
        if let EventKind::ReadinessFinished(run_points) = occurrence.kind {
            print_lines(&run_points_lines(&run_points))?;
            print_line(&format!(
                "draft of config.toml: artel project check {project} --draft"
            ))?;
            return Ok(exit_code_of(
                quick_points.have_a_problem() || run_points.have_a_problem(),
            ));
        }
    }
}

async fn stop_check(mut client: OperatorClient, project: &str) -> Result<ExitCode, ConsoleError> {
    let running_check = client.stop_project_check(project).await?;
    print_line(&format!("stopping the check of {project}"))?;
    let mut followed_check = FollowedCheck::of(client, project, running_check).await?;
    loop {
        match followed_check.feed.next_event().await?.occurrence.kind {
            EventKind::ReadinessCancelled { copy_problems, .. } => {
                print_line(&if copy_problems.is_empty() {
                    format!("the check of {project} is stopped, its working copies are removed")
                } else {
                    format!("the check of {project} is stopped")
                })?;
                print_lines(
                    &copy_problems
                        .iter()
                        .map(copy_problem_line)
                        .collect::<Vec<_>>(),
                )?;
                return Ok(exit_code_of(!copy_problems.is_empty()));
            }
            EventKind::ReadinessFinished(_) => {
                print_line(&format!(
                    "the check of {project} ended before it was stopped"
                ))?;
                return Ok(ExitCode::SUCCESS);
            }
            _ => {}
        }
    }
}

async fn print_last_report(
    mut client: OperatorClient,
    project: &str,
) -> Result<ExitCode, ConsoleError> {
    let report = client.project_readiness(project).await?;
    print_line(&format!("checked {project} at {}", report.finished_at))?;
    print_lines(&quick_points_lines(project, &report.quick))?;
    print_lines(&run_points_lines(&report.runs))?;
    Ok(exit_code_of(
        report.quick.have_a_problem() || report.runs.have_a_problem(),
    ))
}

async fn print_draft(mut client: OperatorClient, project: &str) -> Result<ExitCode, ConsoleError> {
    let report = client.project_readiness(project).await?;
    write!(stdout(), "{}", report.draft)?;
    Ok(ExitCode::SUCCESS)
}

impl FollowedCheck {
    async fn of(
        client: OperatorClient,
        project: &str,
        running_check: RunningReadinessCheck,
    ) -> Result<Self, ConsoleError> {
        let last_seen_sequence_numbers =
            BTreeMap::from([(project.to_owned(), running_check.started_by_event)]);
        Ok(Self {
            project: project.to_owned(),
            feed: client
                .subscribe(Some(project.to_owned()), last_seen_sequence_numbers)
                .await?,
        })
    }

    async fn quick_points(&mut self) -> Result<QuickPoints, ConsoleError> {
        loop {
            if let EventKind::ReadinessPointsFound(points) = self.next_occurrence().await?.kind {
                return Ok(points);
            }
        }
    }

    async fn planned_runs(&mut self) -> Result<Option<PlannedRuns>, ConsoleError> {
        loop {
            match self.next_occurrence().await?.kind {
                EventKind::ReadinessRunsPlanned(planned_runs) => return Ok(Some(planned_runs)),
                EventKind::ReadinessFinished(_) => return Ok(None),
                _ => {}
            }
        }
    }

    async fn next_occurrence(&mut self) -> Result<Occurrence, ConsoleError> {
        let occurrence = self.feed.next_event().await?.occurrence;
        let EventKind::ReadinessCancelled {
            reason,
            copy_problems,
        } = &occurrence.kind
        else {
            return Ok(occurrence);
        };
        print_lines(
            &copy_problems
                .iter()
                .map(copy_problem_line)
                .collect::<Vec<_>>(),
        )?;
        Err(ConsoleError::CheckCancelled {
            project: self.project.clone(),
            reason: cancellation_text(reason),
        })
    }
}

fn exit_code_of(has_a_problem: bool) -> ExitCode {
    if has_a_problem {
        ExitCode::from(EXIT_CODE_OF_A_PROBLEM)
    } else {
        ExitCode::SUCCESS
    }
}

fn print_lines(lines: &[String]) -> Result<(), ConsoleError> {
    for line in lines {
        print_line(line)?;
    }
    Ok(())
}
