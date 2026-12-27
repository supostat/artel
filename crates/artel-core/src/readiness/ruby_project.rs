use artel_proto::CommandKind;

use super::CommittedFiles;
use super::committed_files::{GEMFILE, GEMFILE_LOCK};

const RAILS_PROGRAM: &str = "bin/rails";
const DIRECTORY_OF_RAILS_TESTS: &str = "test";
const RSPEC_GEM: &str = "rspec-core";
const COUNT_OF_RSPEC: &str = "bundle exec rspec --dry-run | awk '/^[0-9]+ examples?,/ {print $1}'";

pub(super) const INSTALLATION: &str = "bundle install";

pub(super) fn is_at_the_root_of(files: &CommittedFiles) -> bool {
    files.contains(GEMFILE)
}

pub(super) fn command_of(kind: CommandKind, files: &CommittedFiles) -> Option<&'static str> {
    match kind {
        CommandKind::Build => None,
        CommandKind::Tests if locks_the_gem(files, RSPEC_GEM) => Some("bundle exec rspec"),
        CommandKind::Tests => (files.contains(RAILS_PROGRAM)
            && files.has_files_below(DIRECTORY_OF_RAILS_TESTS))
        .then_some("bin/rails test"),
        CommandKind::Linter => locks_the_gem(files, "rubocop").then_some("bundle exec rubocop"),
    }
}

pub(super) fn test_count(files: &CommittedFiles) -> Option<&'static str> {
    locks_the_gem(files, RSPEC_GEM).then_some(COUNT_OF_RSPEC)
}

fn locks_the_gem(files: &CommittedFiles, gem: &str) -> bool {
    files.text_of(GEMFILE_LOCK).is_some_and(|lock| {
        lock.lines()
            .any(|line| line.split_whitespace().next() == Some(gem))
    })
}
