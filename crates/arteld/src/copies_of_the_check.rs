use std::path::Path;

use artel_core::visible_line::visible_path;
use artel_proto::{CheckedCopy, CopyProblem, PlannedRuns};
use artel_worktree::{CopyError, ProjectCopies};

const NAME_OF_THE_FIRST_COPY: &str = "first";
const NAME_OF_THE_SECOND_COPY: &str = "second";
const ONLY_AN_UNVERIFIED_LINE_NAMES_IT: &str =
    "arteld left this folder alone: only an unverified line of the journal names it";

pub struct CopiesOfTheCheck {
    pub first: String,
    pub second: String,
}

impl CopiesOfTheCheck {
    pub fn computed_for(copies: &ProjectCopies) -> Result<Self, CopyError> {
        Ok(Self {
            first: directory_as_text(copies, NAME_OF_THE_FIRST_COPY)?,
            second: directory_as_text(copies, NAME_OF_THE_SECOND_COPY)?,
        })
    }

    pub fn of(planned: &PlannedRuns) -> Self {
        Self {
            first: planned.first_copy.clone(),
            second: planned.second_copy.clone(),
        }
    }

    pub fn left_because(&self, failure: &str) -> Vec<CopyProblem> {
        [
            (CheckedCopy::First, &self.first),
            (CheckedCopy::Second, &self.second),
        ]
        .into_iter()
        .map(|(copy, directory)| not_removed(copy, directory, failure))
        .collect()
    }

    pub fn other_folders_named_in(&self, unverified: &PlannedRuns) -> Vec<CopyProblem> {
        [
            (CheckedCopy::First, &unverified.first_copy),
            (CheckedCopy::Second, &unverified.second_copy),
        ]
        .into_iter()
        .filter(|(_, directory)| ![&self.first, &self.second].contains(directory))
        .filter(|(_, directory)| may_be_on_the_disk(directory))
        .map(|(copy, directory)| not_removed(copy, directory, ONLY_AN_UNVERIFIED_LINE_NAMES_IT))
        .collect()
    }
}

fn directory_as_text(copies: &ProjectCopies, name_of_the_copy: &str) -> Result<String, CopyError> {
    Ok(copies
        .directory_of_the_check(name_of_the_copy)?
        .display()
        .to_string())
}

fn may_be_on_the_disk(directory: &str) -> bool {
    Path::new(directory).try_exists().unwrap_or(true)
}

fn not_removed(copy: CheckedCopy, directory: &str, failure: &str) -> CopyProblem {
    CopyProblem::NotRemoved {
        copy,
        directory: visible_path(Path::new(directory)),
        failure: failure.to_owned(),
    }
}
