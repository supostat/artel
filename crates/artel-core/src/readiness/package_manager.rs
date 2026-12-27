use super::CommittedFiles;
use super::committed_files::YARN_LOCK;

const PNPM_LOCK: &str = "pnpm-lock.yaml";
const BUN_LOCKS: [&str; 2] = ["bun.lock", "bun.lockb"];
const NPM_LOCKS: [&str; 2] = ["package-lock.json", "npm-shrinkwrap.json"];
const SECTION_OF_YARN_2_AND_NEWER: &str = "__metadata:";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PackageManager {
    Pnpm,
    YarnClassic,
    YarnBerry,
    Bun,
    Npm,
    NpmWithoutALock,
}

impl PackageManager {
    pub(super) fn of(files: &CommittedFiles) -> Self {
        let has_one_of = |locks: &[&str]| locks.iter().any(|lock| files.contains(lock));
        if has_one_of(&[PNPM_LOCK]) {
            Self::Pnpm
        } else if has_one_of(&[YARN_LOCK]) {
            let is_written_by_yarn_berry = files.text_of(YARN_LOCK).is_some_and(|lock| {
                lock.lines()
                    .any(|line| line.starts_with(SECTION_OF_YARN_2_AND_NEWER))
            });
            if is_written_by_yarn_berry {
                Self::YarnBerry
            } else {
                Self::YarnClassic
            }
        } else if has_one_of(&BUN_LOCKS) {
            Self::Bun
        } else if has_one_of(&NPM_LOCKS) {
            Self::Npm
        } else {
            Self::NpmWithoutALock
        }
    }

    pub(super) fn installation(self) -> &'static str {
        match self {
            Self::Pnpm => "pnpm install --frozen-lockfile",
            Self::YarnClassic => "yarn install --frozen-lockfile",
            Self::YarnBerry => "yarn install --immutable",
            Self::Bun => "bun install --frozen-lockfile",
            Self::Npm => "npm ci",
            Self::NpmWithoutALock => "npm install",
        }
    }

    pub(super) fn run_of(self, script: &str) -> String {
        let program = match self {
            Self::Pnpm => "pnpm",
            Self::YarnClassic | Self::YarnBerry => "yarn",
            Self::Bun => "bun",
            Self::Npm | Self::NpmWithoutALock => "npm",
        };
        format!("{program} run {script}")
    }

    pub(super) fn run_of_an_installed_program(self, command: &str) -> String {
        let runner = match self {
            Self::Pnpm => "pnpm exec",
            Self::YarnClassic | Self::YarnBerry => "yarn run",
            Self::Bun => "bunx",
            Self::Npm | Self::NpmWithoutALock => "npx",
        };
        format!("{runner} {command}")
    }
}
