use artel_proto::{FixedStackName, StackNamePlace};

use super::CommittedFiles;
use super::committed_files::COMPOSE_FILES_IN_SEARCH_ORDER;
use super::env_file::{unquoted, value_of};

pub const VARIABLE_WITH_THE_STACK_NAME: &str = "COMPOSE_PROJECT_NAME";

const NAME_KEY_OF_THE_COMPOSE_FILE: &str = "name:";

#[derive(Debug, Clone, Copy)]
pub struct StackNameSources<'text> {
    pub environment_of_the_daemon: Option<&'text str>,
    pub env_file_of_the_copy: Option<&'text str>,
    pub files: &'text CommittedFiles,
}

impl StackNameSources<'_> {
    pub fn fixed_name(&self) -> Option<FixedStackName> {
        self.name_in_the_environment()
            .or_else(|| self.name_in_the_env_file())
            .or_else(|| self.name_in_a_compose_file())
    }

    fn name_in_the_environment(&self) -> Option<FixedStackName> {
        let name = self
            .environment_of_the_daemon
            .filter(|name| !name.is_empty())?;
        Some(FixedStackName {
            name: name.to_owned(),
            place: StackNamePlace::EnvironmentOfTheDaemon,
        })
    }

    fn name_in_the_env_file(&self) -> Option<FixedStackName> {
        let name = value_of(VARIABLE_WITH_THE_STACK_NAME, self.env_file_of_the_copy?)?;
        Some(FixedStackName {
            name: name.to_owned(),
            place: StackNamePlace::EnvFile,
        })
    }

    fn name_in_a_compose_file(&self) -> Option<FixedStackName> {
        COMPOSE_FILES_IN_SEARCH_ORDER.into_iter().find_map(|file| {
            let name = self
                .files
                .text_of(file)?
                .lines()
                .find_map(|line| line.strip_prefix(NAME_KEY_OF_THE_COMPOSE_FILE))
                .map(unquoted)
                .filter(|name| !name.is_empty())?;
            Some(FixedStackName {
                name: name.to_owned(),
                place: StackNamePlace::ComposeFile {
                    file: file.to_owned(),
                },
            })
        })
    }
}

pub fn copies_would_share_the_stack(
    fixed_name: Option<&FixedStackName>,
    teardown: &[String],
) -> bool {
    fixed_name.is_some() && !teardown.is_empty()
}
