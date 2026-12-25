use std::collections::BTreeSet;

use super::{CopyError, TaskCopy};

pub struct AcceptedState<'copy> {
    copy: &'copy TaskCopy,
    comparison_point: &'copy str,
    base: &'copy str,
    files: String,
    conflicting_files: Vec<String>,
}

impl<'copy> AcceptedState<'copy> {
    pub fn moved_to_the_base(
        copy: &'copy TaskCopy,
        comparison_point: &'copy str,
        base: &'copy str,
    ) -> Result<Self, CopyError> {
        let git = copy.git();
        let holds_the_base_already =
            git.answers_yes(&["merge-base", "--is-ancestor", base, comparison_point])?;
        if holds_the_base_already {
            return Ok(Self {
                copy,
                comparison_point,
                base,
                files: comparison_point.to_owned(),
                conflicting_files: Vec::new(),
            });
        }
        let merged = git.output_even_with_conflicts(&[
            "merge-tree",
            "--write-tree",
            "--allow-unrelated-histories",
            "--no-messages",
            "--name-only",
            "-z",
            comparison_point,
            base,
        ])?;
        let (tree, conflicting_files) = merged.split_once('\0').unwrap_or((&merged, ""));
        Ok(Self {
            copy,
            comparison_point,
            base,
            files: tree.to_owned(),
            conflicting_files: conflicting_files
                .split_terminator('\0')
                .map(str::to_owned)
                .collect(),
        })
    }

    pub fn files_changed_in(
        &self,
        commit: &str,
        path_patterns: &[String],
    ) -> Result<Vec<String>, CopyError> {
        let mut changed_files: BTreeSet<String> = self
            .copy
            .files_changed_between(&self.files, commit, path_patterns)?
            .into_iter()
            .collect();
        changed_files.extend(self.files_accepted_in_conflict(path_patterns)?);
        Ok(changed_files.into_iter().collect())
    }

    fn files_accepted_in_conflict(
        &self,
        path_patterns: &[String],
    ) -> Result<Vec<String>, CopyError> {
        if self.conflicting_files.is_empty() {
            return Ok(Vec::new());
        }
        let mut files_that_match =
            self.copy
                .files_changed_between(self.comparison_point, &self.files, path_patterns)?;
        files_that_match.extend(self.copy.files_changed_between(
            self.base,
            &self.files,
            path_patterns,
        )?);
        files_that_match.retain(|file| self.conflicting_files.contains(file));
        Ok(files_that_match)
    }
}
