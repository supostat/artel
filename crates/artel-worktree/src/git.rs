use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader};
use std::ops::ControlFlow;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use super::CopyError;

const DIRECTORIES_GIT_DOES_NOT_CLIMB_TO: &str = "GIT_CEILING_DIRECTORIES";

pub(crate) struct Git<'directory> {
    directory: &'directory Path,
    variables: Vec<(&'static str, OsString)>,
}

impl<'directory> Git<'directory> {
    pub(crate) fn in_directory(directory: &'directory Path) -> Self {
        Self {
            directory,
            variables: Vec::new(),
        }
    }

    pub(crate) fn only_in_directory(directory: &'directory Path) -> Self {
        let git = Self::in_directory(directory);
        match directory.parent() {
            Some(parent) => git.with_variable(DIRECTORIES_GIT_DOES_NOT_CLIMB_TO, parent),
            None => git,
        }
    }

    pub(crate) fn with_variable(mut self, name: &'static str, value: impl Into<OsString>) -> Self {
        self.variables.push((name, value.into()));
        self
    }

    pub(crate) fn output_of<Argument: AsRef<OsStr>>(
        &self,
        arguments: &[Argument],
    ) -> Result<String, CopyError> {
        let output = self.run(arguments)?;
        if !output.status.success() {
            return Err(self.failure_of(arguments, &output));
        }
        Ok(printed_text(&output))
    }

    pub(crate) fn output_when_found<Argument: AsRef<OsStr>>(
        &self,
        arguments: &[Argument],
    ) -> Result<Option<String>, CopyError> {
        let output = self.run(arguments)?;
        match output.status.code() {
            Some(0) => Ok(Some(printed_text(&output))),
            Some(1) => Ok(None),
            _ => Err(self.failure_of(arguments, &output)),
        }
    }

    pub(crate) fn answers_yes<Argument: AsRef<OsStr>>(
        &self,
        arguments: &[Argument],
    ) -> Result<bool, CopyError> {
        let output = self.run(arguments)?;
        match output.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(self.failure_of(arguments, &output)),
        }
    }

    pub(crate) fn has_reference(&self, reference: &str) -> Result<bool, CopyError> {
        self.answers_yes(&["show-ref", "--verify", "--quiet", reference])
    }

    pub(crate) fn tree_of(&self, revision: &str) -> Result<String, CopyError> {
        self.output_of(&["rev-parse", "--verify", &format!("{revision}^{{tree}}")])
    }

    pub(crate) fn commit_under(&self, checkpoint: &str) -> Result<String, CopyError> {
        self.output_of(&["rev-parse", "--verify", &format!("{checkpoint}^")])
    }

    pub(crate) fn output_even_with_conflicts<Argument: AsRef<OsStr>>(
        &self,
        arguments: &[Argument],
    ) -> Result<String, CopyError> {
        let output = self.run(arguments)?;
        let merged = printed_text(&output);
        let has_merged = matches!(output.status.code(), Some(0 | 1)) && !merged.is_empty();
        if !has_merged {
            return Err(self.failure_of(arguments, &output));
        }
        Ok(merged)
    }

    pub(crate) fn visit_lines_of<Argument: AsRef<OsStr>>(
        &self,
        arguments: &[Argument],
        mut visit: impl FnMut(&str) -> ControlFlow<()>,
    ) -> Result<(), CopyError> {
        let mut running_git = self
            .command(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| CopyError::GitNotStarted { source })?;
        let mut is_stopped_by_the_visitor = false;
        if let Some(printed) = running_git.stdout.take() {
            for line in BufReader::new(printed).split(b'\n') {
                let line = line.map_err(CopyError::io(self.directory))?;
                if visit(&String::from_utf8_lossy(&line)).is_break() {
                    is_stopped_by_the_visitor = true;
                    break;
                }
            }
        }
        let output = running_git
            .wait_with_output()
            .map_err(CopyError::io(self.directory))?;
        match output.status.code() {
            Some(0 | 1) => Ok(()),
            _ if is_stopped_by_the_visitor => Ok(()),
            _ => Err(self.failure_of(arguments, &output)),
        }
    }

    pub(crate) fn command<Argument: AsRef<OsStr>>(&self, arguments: &[Argument]) -> Command {
        let mut command = Command::new("git");
        command
            .arg("-C")
            .arg(self.directory)
            .args(arguments)
            .envs(self.variables.iter().map(|(name, value)| (name, value)));
        command
    }

    fn run<Argument: AsRef<OsStr>>(&self, arguments: &[Argument]) -> Result<Output, CopyError> {
        self.command(arguments)
            .output()
            .map_err(|source| CopyError::GitNotStarted { source })
    }

    fn failure_of<Argument: AsRef<OsStr>>(
        &self,
        arguments: &[Argument],
        output: &Output,
    ) -> CopyError {
        CopyError::GitFailed {
            arguments: arguments
                .iter()
                .map(|argument| argument.as_ref().to_string_lossy())
                .collect::<Vec<_>>()
                .join(" "),
            directory: self.directory.to_owned(),
            output: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        }
    }
}

fn printed_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_owned()
}
