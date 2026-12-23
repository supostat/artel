use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::{Command, Output};

use super::CopyError;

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
        Ok(String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_owned())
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

    fn run<Argument: AsRef<OsStr>>(&self, arguments: &[Argument]) -> Result<Output, CopyError> {
        Command::new("git")
            .arg("-C")
            .arg(self.directory)
            .args(arguments)
            .envs(self.variables.iter().map(|(name, value)| (name, value)))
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
