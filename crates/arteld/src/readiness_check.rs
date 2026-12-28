use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use artel_agents::Launcher;
use artel_core::environment::ListedEnvironment;
use artel_core::readiness::{
    CommittedFiles, ConfigDraft, FoundCommands, INSTRUCTION_FILES, InstructionFile, ProjectGates,
    RunsOfTheCheck, StackNameSources, VARIABLE_WITH_THE_STACK_NAME, copies_would_share_the_stack,
    differences_from_the_checked_commands, secrets_among,
};
use artel_proto::{
    CommandsPoint, EnvironmentPoint, FilesOutsideGitPoint, FixedStackName, InstructionsPoint,
    IsolationPoint, MentionedVariable, NeedOfAFile, NeededFile, PlannedRuns, PointState,
    QuickPoints, ReadinessCancellation, ReasonNotChecked, RunLimits,
};
use artel_worktree::{CheckedCommit, FilesOutsideGit, ProjectCopies};

use crate::copies_under_check::CopiesUnderCheck;
use crate::daemon_error::DaemonError;
use crate::readiness_progress::ReadinessNews;
use crate::readiness_runs::ReadinessRuns;
use crate::readiness_stop::ReadinessStop;
use crate::run_results::RunResults;

const ENV_FILE: &str = ".env";
const NAME_OF_THE_FIRST_COPY: &str = "first";
const NAME_OF_THE_SECOND_COPY: &str = "second";

pub struct ReadinessCheck {
    pub repository: PathBuf,
    pub copies: ProjectCopies,
    pub config_of_the_human: Option<String>,
    pub quick_check_of_the_config: Vec<String>,
    pub gates_of_the_templates: ProjectGates,
    pub environment: ListedEnvironment,
    pub open_tasks: Vec<u64>,
    pub test_count_of_the_config: Option<String>,
    pub output_tail_lines: u32,
    pub limits: RunLimits,
    pub quick_check_limit_milliseconds: u64,
    pub stop: Arc<ReadinessStop>,
    pub launcher: Launcher,
}

struct Findings {
    files: CommittedFiles,
    found_commands: FoundCommands,
    files_outside_git: FilesOutsideGit,
    instruction_files: Vec<InstructionFile>,
    secrets: Vec<String>,
    text_of_the_env_file: Option<String>,
    variables_not_passed: Vec<MentionedVariable>,
}

impl ReadinessCheck {
    pub fn run(self, tell: impl Fn(ReadinessNews)) {
        let last_news = self
            .last_news(&tell)
            .unwrap_or_else(|failure| ReadinessNews::Cancelled {
                reason: ReadinessCancellation::Failed {
                    failure: failure.to_string(),
                },
                copy_problems: Vec::new(),
            });
        if !self.stop.is_abandoned() {
            tell(last_news);
        }
    }

    fn last_news(&self, tell: &dyn Fn(ReadinessNews)) -> Result<ReadinessNews, DaemonError> {
        let commit = self.copies.checked_commit()?;
        let findings = self.findings_in(&commit)?;
        let quick_points = self.quick_points(&commit, &findings)?;
        if let Some(reason) = self.stop.cancellation() {
            return Ok(ReadinessNews::Cancelled {
                reason: reason.clone(),
                copy_problems: Vec::new(),
            });
        }
        tell(ReadinessNews::PointsFound(Box::new(quick_points)));
        let needed_files = paths_of_the_needed(&findings.files_outside_git);
        let config_draft = findings.draft(&needed_files);
        let stack_name = self.name_of_the_shared_stack(&findings);
        let copies = self.copies_with_the_files_of(&config_draft);
        let mut results = if stack_name.is_some() {
            results_without_copies(&findings, ReasonNotChecked::NoWorkingCopies)
        } else if findings.found_commands.gate().is_empty() && self.copies.setup().is_empty() {
            results_without_copies(&findings, ReasonNotChecked::NoCommands)
        } else {
            self.results_of_the_runs(&copies, &commit, &findings, tell)?
        };
        if let Some(reason) = self.stop.cancellation() {
            return Ok(ReadinessNews::Cancelled {
                reason: reason.clone(),
                copy_problems: results.copy_problems,
            });
        }
        let copies_got_the_draft =
            self.config_of_the_human.is_none() && !results.commands.is_empty();
        if copies_got_the_draft {
            results.files_only_from_the_draft = config_draft.files_to_copy();
            results.setup_only_from_the_draft = findings.found_commands.setup().to_vec();
        }
        let isolation = self.isolation_point(stack_name, &results);
        let runs = results.into_points(self.limits, isolation);
        let runs_of_the_check = RunsOfTheCheck {
            timing: &runs.timing,
            quick_check_limit_milliseconds: self.quick_check_limit_milliseconds,
            copies_got_the_files_of_the_draft: copies_got_the_draft,
        };
        let draft = config_draft
            .text(self.config_of_the_human.as_deref(), &runs_of_the_check)
            .map_err(|source| DaemonError::ConfigWithoutADraft { source })?;
        Ok(ReadinessNews::Finished {
            runs: Box::new(runs),
            draft,
        })
    }

    fn results_of_the_runs(
        &self,
        copies: &ProjectCopies,
        commit: &CheckedCommit,
        findings: &Findings,
        tell: &dyn Fn(ReadinessNews),
    ) -> Result<RunResults, DaemonError> {
        let gate: Vec<String> = findings
            .found_commands
            .gate()
            .iter()
            .map(|found| found.command.clone())
            .collect();
        let setup = self.setup_of_the_runs(&findings.found_commands);
        let planned = PlannedRuns {
            first_copy: directory_as_text(copies, NAME_OF_THE_FIRST_COPY)?,
            second_copy: directory_as_text(copies, NAME_OF_THE_SECOND_COPY)?,
            setup: setup.to_vec(),
            gate: gate.clone(),
            teardown: copies.teardown().to_vec(),
            environment_variables: self.environment.named_by_the_project().to_vec(),
            limits: self.limits,
        };
        tell(ReadinessNews::RunsPlanned(planned.clone()));
        let quick_check = self.quick_check_of_the_runs(&findings.found_commands, &gate);
        let test_count = self.test_count_of_the_runs(&findings.found_commands);
        let readiness_runs = ReadinessRuns {
            copies: CopiesUnderCheck {
                copies,
                planned: &planned,
                environment: &self.environment,
                stop: &self.stop,
                launcher: &self.launcher,
                tell,
            },
            commit: commit.id(),
            setup,
            gate: &gate,
            quick_check: &quick_check,
            test_count: &test_count,
            output_tail_lines: self.output_tail_lines,
        };
        Ok(readiness_runs.run())
    }

    fn setup_of_the_runs<'check>(
        &'check self,
        found_commands: &'check FoundCommands,
    ) -> &'check [String] {
        if self.config_of_the_human.is_some() {
            self.copies.setup()
        } else {
            found_commands.setup()
        }
    }

    fn quick_check_of_the_runs(
        &self,
        found_commands: &FoundCommands,
        gate: &[String],
    ) -> Vec<String> {
        if !self.quick_check_of_the_config.is_empty() {
            return Vec::new();
        }
        found_commands
            .quick()
            .iter()
            .filter(|command| !gate.contains(command))
            .cloned()
            .collect()
    }

    fn test_count_of_the_runs(&self, found_commands: &FoundCommands) -> Vec<String> {
        self.test_count_of_the_config
            .as_deref()
            .or(found_commands.test_count())
            .map(str::to_owned)
            .into_iter()
            .collect()
    }

    fn copies_with_the_files_of(&self, config_draft: &ConfigDraft) -> ProjectCopies {
        let copies = self.copies.clone();
        if self.config_of_the_human.is_some() {
            copies
        } else {
            copies.with_files_to_copy(config_draft.files_to_copy())
        }
    }

    fn findings_in(&self, commit: &CheckedCommit) -> Result<Findings, DaemonError> {
        let files = CommittedFiles::read(commit.files().clone(), |path| commit.text_of(path))?;
        let found_commands = FoundCommands::search(&files, self.gates_of_the_templates.clone());
        let files_outside_git = commit.files_outside_git()?;
        let secrets = secrets_among(
            files_outside_git
                .needed()
                .iter()
                .map(|needed| &needed.path)
                .chain(files_outside_git.others())
                .map(String::as_str),
        );
        let mut findings = Findings {
            instruction_files: self.instruction_files(&files)?,
            files,
            found_commands,
            files_outside_git,
            secrets,
            text_of_the_env_file: None,
            variables_not_passed: self.mentioned_variables_not_passed(commit)?,
        };
        if findings.files.contains(ENV_FILE) {
            findings.text_of_the_env_file = commit.text_of(ENV_FILE)?;
        } else if self.will_be_in_the_copy(ENV_FILE, &findings) {
            findings.text_of_the_env_file = self.text_on_the_disk(ENV_FILE)?;
        }
        Ok(findings)
    }

    fn mentioned_variables_not_passed(
        &self,
        commit: &CheckedCommit,
    ) -> Result<Vec<MentionedVariable>, DaemonError> {
        Ok(commit
            .first_files_with_the_words(self.environment.not_passed())?
            .into_iter()
            .map(|(name, file)| MentionedVariable { name, file })
            .collect())
    }

    fn instruction_files(
        &self,
        files: &CommittedFiles,
    ) -> Result<Vec<InstructionFile>, DaemonError> {
        let mut instruction_files = Vec::new();
        for path in INSTRUCTION_FILES {
            let is_in_git = files.contains(path);
            let text = if is_in_git {
                Some(files.text_of(path).unwrap_or_default().to_owned())
            } else {
                self.text_on_the_disk(path)?
            };
            instruction_files.extend(text.map(|text| InstructionFile {
                path: path.to_owned(),
                text,
                is_in_git,
            }));
        }
        Ok(instruction_files)
    }

    fn text_on_the_disk(&self, path: &str) -> Result<Option<String>, DaemonError> {
        let file = self.repository.join(path);
        if !is_a_regular_file(&file)? {
            return Ok(None);
        }
        let contents = fs::read(&file).map_err(DaemonError::io(&file))?;
        Ok(Some(String::from_utf8_lossy(&contents).into_owned()))
    }

    fn will_be_in_the_copy(&self, path: &str, findings: &Findings) -> bool {
        if self.config_of_the_human.is_some() {
            return self.copies.bring_into_a_copy(path);
        }
        findings
            .draft(&paths_of_the_needed(&findings.files_outside_git))
            .files_to_copy()
            .iter()
            .any(|file| file == path)
    }

    fn quick_points(
        &self,
        commit: &CheckedCommit,
        findings: &Findings,
    ) -> Result<QuickPoints, DaemonError> {
        let commands = self.commands_point(&findings.found_commands);
        let uncommitted_files = self.copies.count_uncommitted_files_of_the_repository()?;
        Ok(QuickPoints {
            commit: commit.id().to_owned(),
            uncommitted_files: u64::try_from(uncommitted_files).unwrap_or(u64::MAX),
            open_tasks: self.open_tasks.clone(),
            instructions: self.instructions_point(&findings.instruction_files, &commands),
            files_outside_git: self.files_outside_git_point(findings),
            environment: self.environment_point(findings),
            commands,
        })
    }

    fn commands_point(&self, found_commands: &FoundCommands) -> CommandsPoint {
        let mut commands = found_commands.point();
        if !self.quick_check_of_the_config.is_empty() {
            commands.quick = self.quick_check_of_the_config.clone();
        }
        if !self.copies.setup().is_empty() {
            commands.setup = self.copies.setup().to_vec();
        }
        commands
    }

    fn files_outside_git_point(&self, findings: &Findings) -> FilesOutsideGitPoint {
        let needed: Vec<NeededFile> = findings
            .files_outside_git
            .needed()
            .iter()
            .filter(|needed| !is_an_instruction_file(&needed.path))
            .map(listed)
            .collect();
        let paths_of_the_needed: Vec<String> =
            needed.iter().map(|needed| needed.path.clone()).collect();
        FilesOutsideGitPoint {
            state: PointState::Ok,
            left_out_of_the_copy: self.left_out_of_the_copy(&paths_of_the_needed),
            needed,
            others: findings
                .files_outside_git
                .places_of_the_others()
                .iter()
                .filter(|place| !is_an_instruction_file(place))
                .cloned()
                .collect(),
            secrets: findings.secrets.clone(),
        }
    }

    fn instructions_point(
        &self,
        instruction_files: &[InstructionFile],
        commands: &CommandsPoint,
    ) -> InstructionsPoint {
        let checked_commands: Vec<String> = commands
            .gate
            .iter()
            .map(|found| &found.command)
            .chain(&commands.quick)
            .cloned()
            .collect();
        let files_outside_git: Vec<String> = instruction_files
            .iter()
            .filter(|file| !file.is_in_git)
            .map(|file| file.path.clone())
            .collect();
        InstructionsPoint {
            state: PointState::Ok,
            files: instruction_files
                .iter()
                .map(|file| file.path.clone())
                .collect(),
            left_out_of_the_copy: self.left_out_of_the_copy(&files_outside_git),
            differences: differences_from_the_checked_commands(
                instruction_files,
                &checked_commands,
            ),
        }
    }

    fn environment_point(&self, findings: &Findings) -> EnvironmentPoint {
        EnvironmentPoint {
            state: PointState::Ok,
            passed: self.environment.variables().keys().cloned().collect(),
            named_but_not_set: self.environment.named_but_not_set(),
            not_passed: findings.variables_not_passed.clone(),
            may_be_needed: self
                .environment
                .may_be_needed()
                .filter(|name| !findings.mention_the_variable(name))
                .cloned()
                .collect(),
        }
    }

    fn left_out_of_the_copy(&self, paths: &[String]) -> Vec<String> {
        paths
            .iter()
            .filter(|path| !self.copies.bring_into_a_copy(path))
            .cloned()
            .collect()
    }

    fn name_of_the_shared_stack(&self, findings: &Findings) -> Option<FixedStackName> {
        StackNameSources {
            environment_of_the_daemon: self
                .environment
                .variables()
                .get(VARIABLE_WITH_THE_STACK_NAME)
                .and_then(|name| name.to_str()),
            env_file_of_the_copy: findings.text_of_the_env_file.as_deref(),
            files: &findings.files,
        }
        .fixed_name()
        .filter(|name| copies_would_share_the_stack(Some(name), self.copies.teardown()))
    }

    fn isolation_point(
        &self,
        name_of_the_shared_stack: Option<FixedStackName>,
        results: &RunResults,
    ) -> IsolationPoint {
        let state = if name_of_the_shared_stack.is_some()
            || results.setup_that_passes_only_alone.is_some()
        {
            PointState::Problem
        } else if self.copies.setup().is_empty() {
            PointState::NotChecked {
                reason: ReasonNotChecked::StackNotDescribed,
            }
        } else if let Some(reason) = results.obstacle {
            PointState::NotChecked { reason }
        } else {
            PointState::Ok
        };
        IsolationPoint {
            state,
            stack_name: name_of_the_shared_stack,
            setup_that_passes_only_alone: results.setup_that_passes_only_alone.clone(),
        }
    }
}

impl Findings {
    fn draft<'findings>(
        &'findings self,
        needed_files: &'findings [String],
    ) -> ConfigDraft<'findings> {
        ConfigDraft {
            files: &self.files,
            found_commands: &self.found_commands,
            needed_files,
            instruction_files: &self.instruction_files,
            secrets: &self.secrets,
            variables_not_passed: &self.variables_not_passed,
        }
    }

    fn mention_the_variable(&self, name: &str) -> bool {
        self.variables_not_passed
            .iter()
            .any(|variable| variable.name == name)
    }
}

fn results_without_copies(findings: &Findings, reason: ReasonNotChecked) -> RunResults {
    RunResults {
        has_a_gate: !findings.found_commands.gate().is_empty(),
        obstacle: Some(reason),
        ..RunResults::default()
    }
}

fn directory_as_text(
    copies: &ProjectCopies,
    name_of_the_copy: &str,
) -> Result<String, DaemonError> {
    Ok(copies
        .directory_of_the_check(name_of_the_copy)?
        .display()
        .to_string())
}

fn paths_of_the_needed(files_outside_git: &FilesOutsideGit) -> Vec<String> {
    files_outside_git
        .needed()
        .iter()
        .map(|needed| needed.path.clone())
        .collect()
}

fn is_an_instruction_file(path: &str) -> bool {
    INSTRUCTION_FILES.contains(&path)
}

fn listed(needed: &artel_worktree::NeededFile) -> NeededFile {
    NeededFile {
        path: needed.path.clone(),
        need: match &needed.need {
            artel_worktree::NeedOfAFile::SampleInGit { sample } => NeedOfAFile::SampleInGit {
                sample: sample.clone(),
            },
            artel_worktree::NeedOfAFile::MentionedIn { file } => {
                NeedOfAFile::MentionedIn { file: file.clone() }
            }
        },
    }
}

fn is_a_regular_file(file: &Path) -> Result<bool, DaemonError> {
    match fs::metadata(file) {
        Ok(metadata) => Ok(metadata.is_file()),
        Err(source)
            if matches!(
                source.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(false)
        }
        Err(source) => Err(DaemonError::io(file)(source)),
    }
}
