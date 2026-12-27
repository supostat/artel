use artel_proto::{
    CommandKind, CommandSource, CommandsPoint, FilesOutsideGitPoint, FixedStackName, FoundCommand,
    InstructionsPoint, IsolationPoint, NeedOfAFile, NeededFile, PointState, QuickPoints,
    ReadinessCancellation, ReasonNotChecked, RunPoints, StackNamePlace,
};

const PLACE_FOR_FILES: &str = "add it to `copy` or `share` of [worktree] in config.toml";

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
    lines
}

pub fn run_points_lines(points: &RunPoints) -> Vec<String> {
    let mut lines = vec![
        point_line("timing", points.timing),
        point_line("repeatability", points.repeatability),
    ];
    lines.extend(isolation_lines(&points.isolation));
    lines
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

fn point_line(name: &str, state: PointState) -> String {
    match state {
        PointState::Ok => format!("{name}\tok"),
        PointState::Problem => format!("{name}\tproblem"),
        PointState::NotChecked { reason } => {
            format!("{name}\tnot checked\t{}", reason_text(reason))
        }
    }
}

fn reason_text(reason: ReasonNotChecked) -> &'static str {
    match reason {
        ReasonNotChecked::NoCommands => "there are no commands to run",
        ReasonNotChecked::StackNotDescribed => {
            "config.toml has no `setup`, so the stack of the project is not described"
        }
        ReasonNotChecked::NoWorkingCopies => "the check made no working copies",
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
    format!("\tremark\t{path} does not reach a working copy: {PLACE_FOR_FILES}")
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

fn isolation_lines(point: &IsolationPoint) -> Vec<String> {
    let mut lines = vec![point_line("isolation", point.state)];
    lines.extend(point.stack_name.as_ref().map(stack_name_line));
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
