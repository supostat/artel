use std::iter;
use std::path::Path;
use std::process::{Command, Output};

use super::PushGuardError;

const PUSH_SINK: &str = "/dev/null/push-disabled";
const EMPTY_VALUE_THAT_CLEARS_THE_LIST: &str = "";
const EXIT_CODE_OF_A_MISSING_SETTING: i32 = 1;
const ADDRESS_PREFIXES: [&str; 9] = [
    "/", "./", "../", "file://", "https://", "http://", "ssh://", "git://", "git@",
];

type GitSetting = (String, String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushGuard {
    git_settings: Vec<GitSetting>,
}

impl PushGuard {
    pub fn of_repository(directory: &Path) -> Result<Self, PushGuardError> {
        let listing = output_of_git(directory, &["remote"])?;
        if !listing.status.success() {
            return Err(PushGuardError::RemotesNotListed {
                directory: directory.to_owned(),
                output: String::from_utf8_lossy(&listing.stderr).trim().to_owned(),
            });
        }
        let mut git_settings = Vec::new();
        for remote in String::from_utf8_lossy(&listing.stdout).lines() {
            git_settings.extend(settings_that_close_the_remote(directory, remote)?);
        }
        git_settings.extend(ADDRESS_PREFIXES.iter().map(|prefix| {
            (
                format!("url.{PUSH_SINK}.pushInsteadOf"),
                (*prefix).to_owned(),
            )
        }));
        Ok(Self { git_settings })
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

fn settings_that_close_the_remote(
    directory: &Path,
    remote: &str,
) -> Result<Vec<GitSetting>, PushGuardError> {
    let push_address = format!("remote.{remote}.pushurl");
    let into_the_sink = (push_address.clone(), PUSH_SINK.to_owned());
    let own_push_addresses = own_push_addresses(directory, remote, &push_address)?;
    if own_push_addresses.is_empty() {
        return Ok(vec![into_the_sink]);
    }
    if git_clears_the_push_addresses(directory, remote, &push_address)? {
        return Ok(vec![
            (push_address, EMPTY_VALUE_THAT_CLEARS_THE_LIST.to_owned()),
            into_the_sink,
        ]);
    }
    let own_addresses_replaced = own_push_addresses
        .into_iter()
        .map(|address| (format!("url.{PUSH_SINK}.insteadOf"), address));
    Ok(iter::once(into_the_sink)
        .chain(own_addresses_replaced)
        .collect())
}

fn own_push_addresses(
    directory: &Path,
    remote: &str,
    push_address: &str,
) -> Result<Vec<String>, PushGuardError> {
    let listing = output_of_git(directory, &["config", "--get-all", push_address])?;
    if listing.status.code() == Some(EXIT_CODE_OF_A_MISSING_SETTING) {
        return Ok(Vec::new());
    }
    lines_about_the_remote(remote, &listing)
}

fn git_clears_the_push_addresses(
    directory: &Path,
    remote: &str,
    push_address: &str,
) -> Result<bool, PushGuardError> {
    let cleared = format!("{push_address}={EMPTY_VALUE_THAT_CLEARS_THE_LIST}");
    let into_the_sink = format!("{push_address}={PUSH_SINK}");
    let listing = output_of_git(
        directory,
        &[
            "-c",
            &cleared,
            "-c",
            &into_the_sink,
            "remote",
            "get-url",
            "--push",
            "--all",
            remote,
        ],
    )?;
    Ok(lines_about_the_remote(remote, &listing)? == [PUSH_SINK])
}

fn lines_about_the_remote(remote: &str, listing: &Output) -> Result<Vec<String>, PushGuardError> {
    if !listing.status.success() {
        return Err(PushGuardError::PushAddressesNotRead {
            remote: remote.to_owned(),
            output: String::from_utf8_lossy(&listing.stderr).trim().to_owned(),
        });
    }
    Ok(String::from_utf8_lossy(&listing.stdout)
        .lines()
        .map(str::to_owned)
        .collect())
}

fn output_of_git(directory: &Path, arguments: &[&str]) -> Result<Output, PushGuardError> {
    Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(arguments)
        .output()
        .map_err(|source| PushGuardError::GitNotStarted { source })
}
