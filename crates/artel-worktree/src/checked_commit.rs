use std::collections::{BTreeMap, BTreeSet};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use super::git::Git;
use super::mentions::Mentions;
use super::{CopyError, FilesOutsideGit};

const MODE_OF_A_LINK: &str = "120000";
const TYPE_OF_A_FILE: &str = "blob";
const SEARCH_IN_TEXTS: [&str; 7] = [
    "grep",
    "-I",
    "--no-color",
    "--no-line-number",
    "--no-column",
    "--null",
    "--fixed-strings",
];
const FILES_LEFT_OUT_OF_THE_SEARCH: [&str; 2] = [
    ":(exclude,glob)**/.gitignore",
    ":(exclude,glob)**/.dockerignore",
];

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

    pub fn first_files_with_the_words(
        &self,
        words: &[String],
    ) -> Result<BTreeMap<String, String>, CopyError> {
        let mut first_file_with = BTreeMap::new();
        if words.is_empty() {
            return Ok(first_file_with);
        }
        let mut options = vec!["--word-regexp", "--only-matching"];
        options.extend(words.iter().flat_map(|word| ["-e", word]));
        self.visit_matches(&options, |file, found| {
            let is_a_sought_word = words.iter().any(|word| word == found);
            if is_a_sought_word && !first_file_with.contains_key(found) {
                first_file_with.insert(found.to_owned(), file.to_owned());
            }
            if first_file_with.len() == words.len() {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })?;
        Ok(first_file_with)
    }

    pub(crate) fn find(&self, mentions: &mut Mentions) -> Result<(), CopyError> {
        if mentions.are_all_found() {
            return Ok(());
        }
        self.visit_matches(&["-e", ""], |file, line| {
            mentions.look_at(line, file);
            if mentions.are_all_found() {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })
    }

    fn visit_matches(
        &self,
        options: &[&str],
        mut visit: impl FnMut(&str, &str) -> ControlFlow<()>,
    ) -> Result<(), CopyError> {
        let commit_before_the_path = format!("{}:", self.id);
        let arguments = [
            &SEARCH_IN_TEXTS,
            options,
            &[&self.id, "--"],
            &FILES_LEFT_OUT_OF_THE_SEARCH,
        ]
        .concat();
        self.git().visit_lines_of(&arguments, |line| {
            match line
                .strip_prefix(&commit_before_the_path)
                .and_then(|line| line.split_once('\0'))
            {
                Some((file, found)) => visit(file, found),
                None => ControlFlow::Continue(()),
            }
        })
    }
}

fn describes_a_file_and_not_a_link(description: &str) -> bool {
    let mut fields = description.split(' ');
    fields.next() != Some(MODE_OF_A_LINK) && fields.next() == Some(TYPE_OF_A_FILE)
}
