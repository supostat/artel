use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use artel_core::readiness::{
    CommittedFiles, ConfigDraft, FoundCommands, INSTRUCTION_FILES, InstructionFile, ProjectGates,
    StackNameSources, copies_would_share_the_stack, differences_from_the_checked_commands,
    secrets_among,
};
use artel_proto::{
    CommandsPoint, FilesOutsideGitPoint, FixedStackName, InstructionsPoint, IsolationPoint,
    NeedOfAFile, NeededFile, PointState, QuickPoints, ReasonNotChecked, RunPoints,
};
use artel_worktree::{CheckedCommit, FilesOutsideGit, ProjectCopies};

use crate::daemon_error::DaemonError;
use crate::readiness_progress::ReadinessNews;

const ENV_FILE: &str = ".env";

pub struct ReadinessCheck {
    pub repository: PathBuf,
    pub copies: ProjectCopies,
    pub config_of_the_human: Option<String>,
    pub quick_check_of_the_config: Vec<String>,
    pub gates_of_the_templates: ProjectGates,
    pub stack_name_in_the_environment: Option<String>,
    pub open_tasks: Vec<u64>,
}

struct Findings {
    files: CommittedFiles,
    found_commands: FoundCommands,
    files_outside_git: FilesOutsideGit,
    instruction_files: Vec<InstructionFile>,
    secrets: Vec<String>,
    text_of_the_env_file: Option<String>,
}

impl ReadinessCheck {
    pub fn run(self, tell: impl Fn(ReadinessNews)) {
        if let Err(failure) = self.search_and_tell(&tell) {
            tell(ReadinessNews::Failed {
                failure: failure.to_string(),
            });
        }
    }

    fn search_and_tell(&self, tell: &impl Fn(ReadinessNews)) -> Result<(), DaemonError> {
        let commit = self.copies.checked_commit()?;
        let findings = self.findings_in(&commit)?;
        tell(ReadinessNews::PointsFound(Box::new(
            self.quick_points(&commit, &findings)?,
        )));
        let needed_files = paths_of_the_needed(&findings.files_outside_git);
        let draft = findings
            .draft(&needed_files)
            .text(self.config_of_the_human.as_deref())
            .map_err(|source| DaemonError::ConfigWithoutADraft { source })?;
        tell(ReadinessNews::Finished {
            runs: self.points_without_runs(&findings),
            draft,
        });
        Ok(())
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
        };
        if findings.files.contains(ENV_FILE) {
            findings.text_of_the_env_file = commit.text_of(ENV_FILE)?;
        } else if self.will_be_in_the_copy(ENV_FILE, &findings) {
            findings.text_of_the_env_file = self.text_on_the_disk(ENV_FILE)?;
        }
        Ok(findings)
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

    fn left_out_of_the_copy(&self, paths: &[String]) -> Vec<String> {
        paths
            .iter()
            .filter(|path| !self.copies.bring_into_a_copy(path))
            .cloned()
            .collect()
    }

    fn points_without_runs(&self, findings: &Findings) -> RunPoints {
        let state_of_the_gate = PointState::NotChecked {
            reason: if findings.found_commands.gate().is_empty() {
                ReasonNotChecked::NoCommands
            } else {
                ReasonNotChecked::NoWorkingCopies
            },
        };
        RunPoints {
            timing: state_of_the_gate,
            repeatability: state_of_the_gate,
            isolation: self.isolation_point(findings),
        }
    }

    fn isolation_point(&self, findings: &Findings) -> IsolationPoint {
        let stack_name: Option<FixedStackName> = StackNameSources {
            environment_of_the_daemon: self.stack_name_in_the_environment.as_deref(),
            env_file_of_the_copy: findings.text_of_the_env_file.as_deref(),
            files: &findings.files,
        }
        .fixed_name();
        let shares_the_stack =
            copies_would_share_the_stack(stack_name.as_ref(), self.copies.teardown());
        let state = if shares_the_stack {
            PointState::Problem
        } else {
            PointState::NotChecked {
                reason: if self.copies.setup().is_empty() {
                    ReasonNotChecked::StackNotDescribed
                } else {
                    ReasonNotChecked::NoWorkingCopies
                },
            }
        };
        IsolationPoint {
            state,
            stack_name: stack_name.filter(|_| shares_the_stack),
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
        }
    }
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
