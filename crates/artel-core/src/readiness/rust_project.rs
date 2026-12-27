use artel_proto::CommandKind;

use super::CommittedFiles;
use super::committed_files::CARGO_FILE;

const NEXTEST_CONFIG: &str = ".config/nextest.toml";

pub(super) const FORMAT_CHECK: &str = "cargo fmt --all --check";

pub(super) fn is_at_the_root_of(files: &CommittedFiles) -> bool {
    files.contains(CARGO_FILE)
}

pub(super) fn command_of(kind: CommandKind, files: &CommittedFiles) -> &'static str {
    match kind {
        CommandKind::Build => "cargo build --workspace",
        CommandKind::Tests if files.contains(NEXTEST_CONFIG) => "cargo nextest run --workspace",
        CommandKind::Tests => "cargo test --workspace",
        CommandKind::Linter => "cargo clippy --workspace --all-targets",
    }
}
