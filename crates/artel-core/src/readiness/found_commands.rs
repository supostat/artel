use artel_proto::{
    CommandKind, CommandSource, CommandsPoint, FoundCommand, PointState, UnreadableSource,
};

use super::committed_files::{JUSTFILES_IN_SEARCH_ORDER, MAKEFILES_IN_SEARCH_ORDER, PACKAGE_FILE};
use super::node_project::NodeProject;
use super::tool_call::ToolCall;
use super::{CommittedFiles, ProjectGates, justfile, makefile, ruby_project, rust_project};

const KINDS_IN_THE_ORDER_OF_THE_GATE: [CommandKind; 3] =
    [CommandKind::Build, CommandKind::Tests, CommandKind::Linter];
const KINDS_A_GATE_SHOULD_HAVE: [CommandKind; 2] = [CommandKind::Tests, CommandKind::Linter];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundCommands {
    gate: Vec<FoundCommand>,
    quick: Vec<String>,
    setup: Vec<String>,
    test_count: Option<String>,
    unreadable_sources: Vec<UnreadableSource>,
    build_files_in_subdirectories: Vec<String>,
}

impl FoundCommands {
    pub fn search(files: &CommittedFiles, gates_of_the_templates: ProjectGates) -> Self {
        let ProjectGates {
            commands: commands_of_the_templates,
            unreadable_templates: mut unreadable_sources,
        } = gates_of_the_templates;
        let node_project = NodeProject::read(files).unwrap_or_else(|source| {
            unreadable_sources.push(UnreadableSource {
                file: PACKAGE_FILE.to_owned(),
                reason: source.to_string(),
            });
            None
        });
        let gate: Vec<FoundCommand> = if commands_of_the_templates.is_empty() {
            KINDS_IN_THE_ORDER_OF_THE_GATE
                .into_iter()
                .filter_map(|kind| command_in_the_repository(kind, files, node_project.as_ref()))
                .collect()
        } else {
            commands_of_the_templates
                .into_iter()
                .map(command_of_a_template)
                .collect()
        };
        let mut found = Self {
            quick: quick_check_of(files, &gate),
            setup: installations_for(files, node_project.as_ref()),
            test_count: test_count_of(files, node_project.as_ref()),
            gate,
            unreadable_sources,
            build_files_in_subdirectories: Vec::new(),
        };
        if found.lack(CommandKind::Tests) {
            found.build_files_in_subdirectories = files.build_files_in_subdirectories();
        }
        found
    }

    pub fn gate(&self) -> &[FoundCommand] {
        &self.gate
    }

    pub fn quick(&self) -> &[String] {
        &self.quick
    }

    pub fn setup(&self) -> &[String] {
        &self.setup
    }

    pub fn test_count(&self) -> Option<&str> {
        self.test_count.as_deref()
    }

    pub fn unreadable_sources(&self) -> &[UnreadableSource] {
        &self.unreadable_sources
    }

    pub fn build_files_in_subdirectories(&self) -> &[String] {
        &self.build_files_in_subdirectories
    }

    pub fn point(&self) -> CommandsPoint {
        let has_a_problem = self.lack(CommandKind::Tests) || !self.unreadable_sources.is_empty();
        CommandsPoint {
            state: if has_a_problem {
                PointState::Problem
            } else {
                PointState::Ok
            },
            gate: self.gate.clone(),
            quick: self.quick.clone(),
            setup: self.setup.clone(),
            missing: KINDS_A_GATE_SHOULD_HAVE
                .into_iter()
                .filter(|kind| self.lack(*kind))
                .collect(),
            unreadable: self.unreadable_sources.clone(),
            build_files_in_subdirectories: self.build_files_in_subdirectories.clone(),
        }
    }

    pub fn lack(&self, kind: CommandKind) -> bool {
        self.gate
            .iter()
            .all(|command| !command.kinds.is_empty() && !command.kinds.contains(&kind))
    }
}

fn command_in_the_repository(
    kind: CommandKind,
    files: &CommittedFiles,
    node_project: Option<&NodeProject>,
) -> Option<FoundCommand> {
    let names = names_of(kind);
    let from_the_makefile = || {
        let makefile = files.first_text_of(&MAKEFILES_IN_SEARCH_ORDER)?;
        let target = names
            .iter()
            .find(|target| makefile::declares_target(makefile, target))?;
        Some((format!("make {target}"), CommandSource::Makefile))
    };
    let from_the_justfile = || {
        let justfile = files.first_text_of(&JUSTFILES_IN_SEARCH_ORDER)?;
        let recipe = names.iter().find(|recipe| {
            justfile::declares_recipe_without_required_arguments(justfile, recipe)
        })?;
        Some((format!("just {recipe}"), CommandSource::Justfile))
    };
    let from_the_package_scripts = || {
        let run = names
            .iter()
            .find_map(|script| node_project?.run_of(script))?;
        Some((run, CommandSource::PackageScripts))
    };
    let from_the_build_tool = || {
        let command = if rust_project::is_at_the_root_of(files) {
            rust_project::command_of(kind, files)
        } else if ruby_project::is_at_the_root_of(files) {
            ruby_project::command_of(kind, files)?
        } else {
            return None;
        };
        Some((command.to_owned(), CommandSource::BuildTool))
    };
    let (command, source) = from_the_makefile()
        .or_else(from_the_justfile)
        .or_else(from_the_package_scripts)
        .or_else(from_the_build_tool)?;
    Some(FoundCommand {
        command,
        kinds: vec![kind],
        source,
    })
}

fn names_of(kind: CommandKind) -> &'static [&'static str] {
    match kind {
        CommandKind::Build => &["build"],
        CommandKind::Tests => &["test", "tests"],
        CommandKind::Linter => &["lint"],
    }
}

fn command_of_a_template(command: String) -> FoundCommand {
    let mut kinds = Vec::new();
    for call in ToolCall::all_in(&command) {
        if !kinds.contains(&call.kind()) {
            kinds.push(call.kind());
        }
    }
    FoundCommand {
        command,
        kinds,
        source: CommandSource::WorkflowTemplate,
    }
}

fn quick_check_of(files: &CommittedFiles, gate: &[FoundCommand]) -> Vec<String> {
    if rust_project::is_at_the_root_of(files) {
        return vec![rust_project::FORMAT_CHECK.to_owned()];
    }
    gate.iter()
        .find(|command| command.kinds == [CommandKind::Linter])
        .map(|linter| linter.command.clone())
        .into_iter()
        .collect()
}

fn test_count_of(files: &CommittedFiles, node_project: Option<&NodeProject>) -> Option<String> {
    if rust_project::is_at_the_root_of(files) {
        return Some(rust_project::test_count(files).to_owned());
    }
    ruby_project::test_count(files)
        .map(str::to_owned)
        .or_else(|| node_project.and_then(NodeProject::test_count))
}

fn installations_for(files: &CommittedFiles, node_project: Option<&NodeProject>) -> Vec<String> {
    let of_node = node_project.map(NodeProject::installation);
    let of_ruby = ruby_project::is_at_the_root_of(files).then_some(ruby_project::INSTALLATION);
    of_node
        .into_iter()
        .chain(of_ruby)
        .map(str::to_owned)
        .collect()
}
