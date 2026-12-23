use std::path::Path;
use std::process::Command;

use super::PushGuardError;

const PUSH_SINK: &str = "/dev/null/push-disabled";
const ADDRESS_PREFIXES: [&str; 7] = [
    "/", "file://", "https://", "http://", "ssh://", "git://", "git@",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushGuard {
    git_settings: Vec<(String, String)>,
}

impl PushGuard {
    pub fn of_repository(directory: &Path) -> Result<Self, PushGuardError> {
        let listing = Command::new("git")
            .arg("-C")
            .arg(directory)
            .arg("remote")
            .output()
            .map_err(|source| PushGuardError::GitNotStarted { source })?;
        if !listing.status.success() {
            return Err(PushGuardError::RemotesNotListed {
                directory: directory.to_owned(),
                output: String::from_utf8_lossy(&listing.stderr).trim().to_owned(),
            });
        }
        let remotes = String::from_utf8_lossy(&listing.stdout);
        let push_addresses_of_remotes = remotes
            .lines()
            .map(|remote| (format!("remote.{remote}.pushurl"), PUSH_SINK.to_owned()));
        let rewritten_prefixes = ADDRESS_PREFIXES.iter().map(|prefix| {
            (
                format!("url.{PUSH_SINK}.pushInsteadOf"),
                (*prefix).to_owned(),
            )
        });
        Ok(Self {
            git_settings: push_addresses_of_remotes
                .chain(rewritten_prefixes)
                .collect(),
        })
    }

    pub(crate) fn environment(&self) -> Vec<(String, String)> {
        let mut environment = vec![(
            "GIT_CONFIG_COUNT".to_owned(),
            self.git_settings.len().to_string(),
        )];
        for (position, (key, value)) in self.git_settings.iter().enumerate() {
            environment.push((format!("GIT_CONFIG_KEY_{position}"), key.clone()));
            environment.push((format!("GIT_CONFIG_VALUE_{position}"), value.clone()));
        }
        environment
    }
}
