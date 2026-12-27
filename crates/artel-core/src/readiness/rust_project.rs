use artel_proto::CommandKind;

use super::CommittedFiles;
use super::committed_files::CARGO_FILE;

const NEXTEST_CONFIG: &str = ".config/nextest.toml";

pub(super) const FORMAT_CHECK: &str = "cargo fmt --all --check";

const COUNT_OF_CARGO_TEST: &str = "cargo test --workspace -- --list | grep -c ': test$'";
const COUNT_OF_NEXTEST: &str =
    "cargo nextest list --workspace --message-format oneline | grep -c ' '";

pub(super) fn is_at_the_root_of(files: &CommittedFiles) -> bool {
    files.contains(CARGO_FILE)
}

pub(super) fn command_of(kind: CommandKind, files: &CommittedFiles) -> &'static str {
    match kind {
        CommandKind::Build => "cargo build --workspace",
        CommandKind::Tests if is_tested_by_nextest(files) => "cargo nextest run --workspace",
        CommandKind::Tests => "cargo test --workspace",
        CommandKind::Linter => "cargo clippy --workspace --all-targets",
    }
}

pub(super) fn test_count(files: &CommittedFiles) -> &'static str {
    if is_tested_by_nextest(files) {
        COUNT_OF_NEXTEST
    } else {
        COUNT_OF_CARGO_TEST
    }
}

fn is_tested_by_nextest(files: &CommittedFiles) -> bool {
    files.contains(NEXTEST_CONFIG)
}
