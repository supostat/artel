use std::collections::BTreeSet;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use super::git::Git;
use super::mentions::Mentions;
use super::{CopyError, FilesOutsideGit};

const MODE_OF_A_LINK: &str = "120000";
const TYPE_OF_A_FILE: &str = "blob";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedCommit {
    repository: PathBuf,
    id: String,
    files: BTreeSet<String>,
    files_with_a_text: BTreeSet<String>,
}

impl CheckedCommit {
    pub(crate) fn at(repository: &Path, start_point: &str) -> Result<Self, CopyError> {
        let git = Git::in_directory(repository);
        let id = git.output_of(&[
            "rev-parse",
            "--verify",
            &format!("{start_point}^{{commit}}"),
        ])?;
        let tree = git.output_of(&["ls-tree", "-r", "-z", "--full-tree", &id])?;
        let mut files = BTreeSet::new();
        let mut files_with_a_text = BTreeSet::new();
        for (description, path) in tree
            .split_terminator('\0')
            .filter_map(|entry| entry.split_once('\t'))
        {
            files.insert(path.to_owned());
            if describes_a_file_and_not_a_link(description) {
                files_with_a_text.insert(path.to_owned());
            }
        }
        Ok(Self {
            repository: repository.to_owned(),
            id,
            files,
            files_with_a_text,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn files(&self) -> &BTreeSet<String> {
        &self.files
    }

    pub fn text_of(&self, path: &str) -> Result<Option<String>, CopyError> {
        if !self.files_with_a_text.contains(path) {
            return Ok(None);
        }
        self.git()
            .output_of(&["cat-file", "blob", &format!("{}:{path}", self.id)])
            .map(Some)
    }

    pub fn files_outside_git(&self) -> Result<FilesOutsideGit, CopyError> {
        FilesOutsideGit::around(self)
    }

    pub(crate) fn repository(&self) -> &Path {
        &self.repository
    }

    pub(crate) fn git(&self) -> Git<'_> {
        Git::in_directory(&self.repository)
    }

    pub(crate) fn find(&self, mentions: &mut Mentions) -> Result<(), CopyError> {
        if mentions.are_all_found() {
            return Ok(());
        }
        let commit_before_the_path = format!("{}:", self.id);
        self.git().visit_lines_of(
            &[
                "grep",
                "-I",
                "--no-color",
                "--no-line-number",
                "--no-column",
                "--null",
                "--fixed-strings",
                "-e",
                "",
                &self.id,
                "--",
                ":(exclude,glob)**/.gitignore",
                ":(exclude,glob)**/.dockerignore",
            ],
            |line| {
                let Some((file, text)) = line
                    .strip_prefix(&commit_before_the_path)
                    .and_then(|line| line.split_once('\0'))
                else {
                    return ControlFlow::Continue(());
                };
                mentions.look_at(text, file);
                if mentions.are_all_found() {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            },
        )
    }
}

fn describes_a_file_and_not_a_link(description: &str) -> bool {
    let mut fields = description.split(' ');
    fields.next() != Some(MODE_OF_A_LINK) && fields.next() == Some(TYPE_OF_A_FILE)
}
