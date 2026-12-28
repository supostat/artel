use std::iter;

use artel_proto::{
    CheckStage, CommandKind, CommandSource, CommandsPoint, CopiesPoint, CopyProblem,
    EnvironmentPoint, FilesOutsideGitPoint, FixedStackName, FoundCommand, InstructionsPoint,
    IsolationPoint, MeasuredCommand, NeedOfAFile, NeededFile, PlannedRuns, QuickPoints,
    ReadinessCancellation, RunLimits, RunPoints, StackNamePlace, TimingPoint,
};

use crate::check_progress_line::{copy_text, outcome_text, stage_text};
use crate::duration_text::duration_text;
use crate::point_line::point_line;
use crate::repeatability_lines::repeatability_lines;

const PLACE_FOR_FILES: &str = "add it to `copy` or `share` of [worktree] in config.toml";
const PLACE_FOR_VARIABLES: &str = "name it in `env` of [safety] in config.toml";

pub fn quick_points_lines(project: &str, points: &QuickPoints) -> Vec<String> {
    let mut lines = vec![format!("commit\t{}", points.commit)];
    if points.uncommitted_files > 0 {
        lines.push(format!(
            "\tremark\tthe check does not see uncommitted files: {}",
            points.uncommitted_files
        ));
    }
    if !points.open_tasks.is_empty() {
        let open_tasks: Vec<String> = points
            .open_tasks
            .iter()
            .map(|task| format!("{project}/{task}"))
            .collect();
        lines.push(format!(
            "\tremark\topen tasks take time and ports from the check: {}",
            open_tasks.join(", ")
        ));
    }
    lines.extend(commands_lines(&points.commands));
    lines.extend(files_outside_git_lines(&points.files_outside_git));
    lines.extend(instructions_lines(&points.instructions));
    lines.extend(environment_lines(&points.environment));
    lines
}

pub fn planned_runs_lines(project: &str, planned_runs: Option<&PlannedRuns>) -> Vec<String> {
    let report = format!("artel project check {project} --last");
    let Some(planned_runs) = planned_runs else {
        return vec![format!("the check ran no commands, its report: {report}")];
    };
    let mut lines = vec![
        "the check goes on in arteld and runs these commands in each of two new working copies:"
            .to_owned(),
    ];
    for (stage, commands) in [("setup", &planned_runs.setup), ("gate", &planned_runs.gate)] {
        lines.extend(
            commands
                .iter()
                .map(|command| format!("\t{stage}\t{command}")),
        );
    }
    lines.push(format!("its report: {report}"));
    lines.push(format!("to stop it: artel project check {project} --stop"));
    lines
}

pub fn run_points_lines(points: &RunPoints) -> Vec<String> {
    let mut lines = copies_lines(&points.copies);
    lines.extend(timing_lines(&points.timing));
    lines.extend(repeatability_lines(&points.repeatability));
    lines.extend(isolation_lines(&points.isolation));
    lines
}

pub fn copy_problem_line(problem: &CopyProblem) -> String {
    match problem {
        CopyProblem::NotCreated { copy, failure } => {
            format!("\tproblem\t{} is not created: {failure}", copy_text(*copy))
        }
        CopyProblem::SetupFailed { copy, command } => {
            format!(
                "\tproblem\tsetup of the {} failed: {command}",
                copy_text(*copy)
            )
        }
        CopyProblem::SetupNotRepeatable { command } => format!(
            "\tproblem\tsetup passed in the first copy, but failed in the second copy even without the first one: {command}"
        ),
        CopyProblem::TeardownFailed { copy, command } => format!(
            "\tproblem\tteardown of the {} failed: {command}",
            copy_text(*copy)
        ),
        CopyProblem::NotRemoved {
            copy,
            directory,
            failure,
        } => format!(
            "\tproblem\t{} stays in {directory}: {failure}",
            copy_text(*copy)
        ),
    }
}

pub fn cancellation_text(reason: &ReadinessCancellation) -> String {
    match reason {
        ReadinessCancellation::StoppedByTheHuman => "it was stopped".to_owned(),
        ReadinessCancellation::LeftByTheDaemon => {
            "arteld was restarted or the project was taken out of the config".to_owned()
        }
        ReadinessCancellation::Failed { failure } => failure.clone(),
    }
}

fn commands_lines(point: &CommandsPoint) -> Vec<String> {
    let mut lines = vec![point_line("commands", point.state)];
    lines.extend(
        point
            .setup
            .iter()
            .map(|command| format!("\tsetup\t{command}")),
    );
    lines.extend(point.gate.iter().map(gate_line));
    lines.extend(
        point
            .quick
            .iter()
            .map(|command| format!("\tquick check\t{command}")),
    );
    lines.extend(point.missing.iter().map(|kind| {
        let weight = match kind {
            CommandKind::Tests => "problem",
            CommandKind::Build | CommandKind::Linter => "remark",
        };
        format!("\t{weight}\tno {} command is found", kind_text(*kind))
    }));
    lines.extend(
        point
            .unreadable
            .iter()
            .map(|source| format!("\tproblem\t{} is not read: {}", source.file, source.reason)),
    );
    lines.extend(
        point
            .build_files_in_subdirectories
            .iter()
            .map(|file| format!("\tremark\t{file} is not searched, only the root is")),
    );
    lines
}

fn gate_line(found: &FoundCommand) -> String {
    let kinds: Vec<&str> = found.kinds.iter().map(|kind| kind_text(*kind)).collect();
    let kinds = if kinds.is_empty() {
        "unknown kind".to_owned()
    } else {
        kinds.join(", ")
    };
    format!(
        "\tgate\t{}\t{kinds}\tfrom {}",
        found.command,
        source_text(found.source)
    )
}

fn kind_text(kind: CommandKind) -> &'static str {
    match kind {
        CommandKind::Build => "build",
        CommandKind::Tests => "test",
        CommandKind::Linter => "linter",
    }
}

fn source_text(source: CommandSource) -> &'static str {
    match source {
        CommandSource::WorkflowTemplate => "a workflow template of the project",
        CommandSource::Makefile => "the makefile",
        CommandSource::Justfile => "the justfile",
        CommandSource::PackageScripts => "the scripts of package.json",
        CommandSource::BuildTool => "the build tool",
    }
}

fn files_outside_git_lines(point: &FilesOutsideGitPoint) -> Vec<String> {
    let mut lines = vec![point_line("files outside git", point.state)];
    lines.extend(point.needed.iter().map(needed_line));
    lines.extend(
        point
            .left_out_of_the_copy
            .iter()
            .map(|path| left_out_line(path)),
    );
    lines.extend(point.others.iter().map(|path| format!("\tother\t{path}")));
    lines.extend(
        point
            .secrets
            .iter()
            .map(|path| format!("\tremark\t{path} looks like a secret")),
    );
    lines
}

fn needed_line(needed: &NeededFile) -> String {
    let need = match &needed.need {
        NeedOfAFile::SampleInGit { sample } => format!("its sample {sample} is in git"),
        NeedOfAFile::MentionedIn { file } => format!("{file} mentions it"),
    };
    format!("\tneeded\t{}\t{need}", needed.path)
}

fn left_out_line(path: &str) -> String {
    format!("\tremark\t{path} does not reach the working copy of a task: {PLACE_FOR_FILES}")
}

fn instructions_lines(point: &InstructionsPoint) -> Vec<String> {
    let mut lines = vec![point_line("instructions", point.state)];
    if point.files.is_empty() {
        lines.push("\tremark\tthe repository has no instructions for agents".to_owned());
    }
    lines.extend(point.files.iter().map(|path| format!("\tfile\t{path}")));
    lines.extend(
        point
            .left_out_of_the_copy
            .iter()
            .map(|path| left_out_line(path)),
    );
    lines.extend(point.differences.iter().map(|difference| {
        format!(
            "\tremark\t{} names `{}`, neither the gate nor the quick check runs it",
            difference.file, difference.command
        )
    }));
    lines
}

fn environment_lines(point: &EnvironmentPoint) -> Vec<String> {
    let mut lines = vec![point_line("environment", point.state)];
    if !point.passed.is_empty() {
        lines.push(format!("\tpassed\t{}", point.passed.join(", ")));
    }
    lines.extend(point.named_but_not_set.iter().map(|name| {
        format!("\tremark\t{name} is named in `env` of [safety], but it is not set in arteld")
    }));
    lines.extend(point.not_passed.iter().map(|variable| {
        format!(
            "\tremark\t{} mentions {}, which is set in arteld but not passed to commands: {PLACE_FOR_VARIABLES}",
            variable.file, variable.name
        )
    }));
    if !point.may_be_needed.is_empty() {
        lines.push(format!(
            "\tremark\tset in arteld but not passed to commands: {}. A program that needs such a variable often fails without naming it: {PLACE_FOR_VARIABLES}",
            point.may_be_needed.join(", ")
        ));
    }
    lines
}

fn copies_lines(point: &CopiesPoint) -> Vec<String> {
    let mut lines = vec![point_line("working copies", point.state)];
    lines.extend(point.problems.iter().map(copy_problem_line));
    if !point.files_only_from_the_draft.is_empty() {
        lines.push(format!(
            "\tremark\tonly the draft brought these files, a task goes without them until config.toml names them: {}",
            point.files_only_from_the_draft.join(", ")
        ));
    }
    lines.extend(point.setup_only_from_the_draft.iter().map(|command| {
        format!(
            "\tremark\tonly the draft brought this setup, a task goes without it until config.toml names it: {command}"
        )
    }));
    lines
}

fn timing_lines(point: &TimingPoint) -> Vec<String> {
    let mut lines = vec![point_line("timing", point.state)];
    lines.extend(point.commands.iter().map(measured_command_line));
    if let Some(limits) = point.limits {
        lines.extend(limits_lines(point, limits));
    }
    lines
}

fn measured_command_line(measured: &MeasuredCommand) -> String {
    let prints_no_number =
        measured.stage == CheckStage::TestCount && measured.is_green() && measured.tests.is_none();
    let outcome = if prints_no_number {
        "passed, but printed no number".to_owned()
    } else {
        outcome_text(measured.exit_code, measured.timed_out, measured.tests)
    };
    format!(
        "\t{}\t{}\t{}\t{outcome}\t{}",
        copy_text(measured.copy),
        stage_text(measured.stage),
        measured.command,
        duration_text(measured.duration_milliseconds)
    )
}

fn limits_lines(point: &TimingPoint, limits: RunLimits) -> Vec<String> {
    [
        (
            "setup or teardown of a copy",
            limits.copy_script_milliseconds,
            point.milliseconds_of_the_longest_copy_script(),
        ),
        (
            "a command of the gate",
            limits.gate_command_milliseconds,
            point.milliseconds_of_the_longest_gate_command(),
        ),
    ]
    .into_iter()
    .flat_map(|(limited, limit, longest)| {
        let limit_line = format!("\tlimit\t{limited}\t{}", duration_text(limit));
        let is_close = longest > limit / 2;
        let remark = is_close.then(|| {
            format!(
                "\tremark\t{limited} took {}, more than half of its limit",
                duration_text(longest)
            )
        });
        iter::once(limit_line).chain(remark)
    })
    .collect()
}

fn isolation_lines(point: &IsolationPoint) -> Vec<String> {
    let mut lines = vec![point_line("isolation", point.state)];
    lines.extend(point.stack_name.as_ref().map(stack_name_line));
    lines.extend(point.setup_that_passes_only_alone.as_ref().map(|command| {
        format!(
            "\tproblem\tsetup of the second copy failed beside the first copy and passed without it: {command}"
        )
    }));
    lines
}

fn stack_name_line(stack_name: &FixedStackName) -> String {
    let place = match &stack_name.place {
        StackNamePlace::EnvironmentOfTheDaemon => "the environment of arteld".to_owned(),
        StackNamePlace::EnvFile => ".env".to_owned(),
        StackNamePlace::ComposeFile { file } => file.clone(),
    };
    format!(
        "\tproblem\tstack name `{}` is fixed in {place}: `teardown` of a copy would take down the main stack",
        stack_name.name
    )
}
