use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::OsStr;
use std::io::{self, PipeWriter, Write};
use std::os::unix::ffi::OsStrExt;
use std::panic;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;

use super::committed_file::CommittedFile;
use super::found_file::{LARGEST_READ_FILE_IN_BYTES, copy_with_sha256};
use super::{DataDirectoryError, composed_path::composed};

const SETTINGS_INDEPENDENT_OF_THE_USER: [&str; 8] = [
    "-c",
    "user.name=Artel",
    "-c",
    "user.email=artel@localhost",
    "-c",
    "commit.gpgsign=false",
    "-c",
    "core.hooksPath=/dev/null",
];

const LIST_OF_A_COMMIT: [&str; 3] = ["ls-tree", "-r", "-z"];
const CONTENTS_OF_OBJECTS: [&str; 2] = ["cat-file", "--batch"];
const SIZES_OF_OBJECTS: [&str; 2] = ["cat-file", "--batch-check"];
const NEW_OBJECT: [&str; 3] = ["hash-object", "-w", "--stdin"];
const BESIDE_THE_ROOT: &[u8] = b"./";
const VARIABLE_WITH_THE_INDEX: &str = "GIT_INDEX_FILE";

pub(crate) struct DataRepository<'path> {
    root: &'path Path,
    index: Option<&'path Path>,
}

impl<'path> DataRepository<'path> {
    pub(super) fn at(root: &'path Path) -> Self {
        Self { root, index: None }
    }

    pub(super) fn answer(&self, arguments: &[&str]) -> Result<Vec<u8>, DataDirectoryError> {
        self.answer_to(b"", arguments)
    }

    pub(super) fn last_commit(&self) -> Result<Option<String>, DataDirectoryError> {
        let arguments = ["rev-parse", "--verify", "--quiet", "HEAD"];
        let (output, ()) = self.run(&arguments, |_| Ok(()))?;
        match output.status.code() {
            Some(0) => Ok(Some(text_of(&output.stdout))),
            Some(1) => Ok(None),
            _ => Err(self.failure_of(&arguments, &output)),
        }
    }

    pub(crate) fn files_of(
        &self,
        commit: &str,
    ) -> Result<BTreeMap<PathBuf, CommittedFile>, DataDirectoryError> {
        let mut arguments = LIST_OF_A_COMMIT.to_vec();
        arguments.push(commit);
        self.answer(&arguments)?
            .split(|byte| *byte == 0)
            .filter(|line| !line.is_empty())
            .map(|line| listed_file(line).ok_or_else(|| self.not_understood(&arguments)))
            .collect()
    }

    pub(super) fn files_still_kept_in(
        &self,
        commit: &str,
    ) -> Result<Option<BTreeMap<PathBuf, CommittedFile>>, DataDirectoryError> {
        match self.files_of(commit) {
            Ok(files) => Ok(Some(files)),
            Err(DataDirectoryError::GitFailed { .. }) => Ok(None),
            Err(failure) => Err(failure),
        }
    }

    pub(crate) fn contents_of(
        &self,
        objects: &BTreeSet<&str>,
    ) -> Result<BTreeMap<String, Vec<u8>>, DataDirectoryError> {
        if objects.is_empty() {
            return Ok(BTreeMap::new());
        }
        let answer = self.answer_to(names_of(objects).as_bytes(), &CONTENTS_OF_OBJECTS)?;
        let mut contents = BTreeMap::new();
        let mut unread = answer.as_slice();
        while !unread.is_empty() {
            let (object, rest) =
                next_object(unread).ok_or_else(|| self.not_understood(&CONTENTS_OF_OBJECTS))?;
            if let Some((name, content)) = object {
                contents.insert(name, content.to_vec());
            }
            unread = rest;
        }
        Ok(contents)
    }

    pub(super) fn objects_too_large_to_read(
        &self,
        objects: &BTreeSet<&str>,
    ) -> Result<BTreeSet<String>, DataDirectoryError> {
        let answer = self.answer_to(names_of(objects).as_bytes(), &SIZES_OF_OBJECTS)?;
        Ok(text_of(&answer)
            .lines()
            .filter_map(|line| {
                let mut words = line.split(' ');
                let (object, _kind) = (words.next()?, words.next()?);
                let size: u64 = words.next()?.parse().ok()?;
                (size > LARGEST_READ_FILE_IN_BYTES).then(|| object.to_owned())
            })
            .collect())
    }

    pub(crate) fn content_behind(&self, reference: &str) -> Result<Vec<u8>, DataDirectoryError> {
        self.answer(&["cat-file", "blob", reference])
    }

    pub(super) fn excluded_among(
        &self,
        paths: &[&Path],
    ) -> Result<BTreeSet<PathBuf>, DataDirectoryError> {
        let arguments = ["check-ignore", "-z", "--stdin", "--no-index"];
        let mut asked = Vec::new();
        for path in paths {
            asked.extend_from_slice(BESIDE_THE_ROOT);
            asked.extend_from_slice(path.as_os_str().as_bytes());
            asked.push(0);
        }
        let (output, ()) = self.run(&arguments, |git| git.write_all(&asked))?;
        if !matches!(output.status.code(), Some(0 | 1)) {
            return Err(self.failure_of(&arguments, &output));
        }
        Ok(output
            .stdout
            .split(|byte| *byte == 0)
            .filter_map(|path| path.strip_prefix(BESIDE_THE_ROOT))
            .map(|path| PathBuf::from(OsStr::from_bytes(path)))
            .collect())
    }

    pub(crate) fn object_with(&self, content: &[u8]) -> Result<String, DataDirectoryError> {
        self.answer_to(content, &NEW_OBJECT)
            .map(|answer| text_of(&answer))
    }

    pub(crate) fn object_with_the_file(
        &self,
        path: &Path,
        sha256: &str,
    ) -> Result<String, DataDirectoryError> {
        let file = self.root.join(path);
        let (output, sha256_of_the_written) =
            self.run(&NEW_OBJECT, |git| Ok(copy_with_sha256(&file, git).ok()))?;
        if !output.status.success() {
            return Err(self.failure_of(&NEW_OBJECT, &output));
        }
        if sha256_of_the_written.as_deref() != Some(sha256) {
            return Err(DataDirectoryError::ChangedWhileRecorded { path: file });
        }
        Ok(text_of(&output.stdout))
    }

    pub(super) fn commit(
        &self,
        files: &BTreeMap<PathBuf, CommittedFile>,
        message: &str,
    ) -> Result<String, DataDirectoryError> {
        self.fill_the_index(files)?;
        self.answer(&["commit", "--quiet", "--allow-empty", "--message", message])?;
        self.answer(&["rev-parse", "HEAD"])
            .map(|answer| text_of(&answer))
    }

    pub(super) fn commit_that_begins_a_history(
        &self,
        files: &BTreeMap<PathBuf, CommittedFile>,
        message: &str,
    ) -> Result<String, DataDirectoryError> {
        self.fill_the_index(files)?;
        let tree = text_of(&self.answer(&["write-tree"])?);
        let commit = self.commit_of_the_tree(&tree, None, message)?;
        self.point_the_reference("HEAD", &commit)?;
        Ok(commit)
    }

    pub(crate) fn tree_of(
        &self,
        files: &BTreeMap<PathBuf, CommittedFile>,
    ) -> Result<String, DataDirectoryError> {
        let directory_of_the_index =
            tempfile::tempdir().map_err(DataDirectoryError::io(&env::temp_dir()))?;
        let index = directory_of_the_index.path().join("index");
        let beside_the_index_of_the_human = DataRepository {
            root: self.root,
            index: Some(&index),
        };
        beside_the_index_of_the_human.fill_the_index(files)?;
        beside_the_index_of_the_human
            .answer(&["write-tree"])
            .map(|answer| text_of(&answer))
    }

    pub(crate) fn commit_of_the_tree(
        &self,
        tree: &str,
        parent: Option<&str>,
        message: &str,
    ) -> Result<String, DataDirectoryError> {
        let mut arguments = vec!["commit-tree", tree, "-m", message];
        if let Some(parent) = parent {
            arguments.extend(["-p", parent]);
        }
        self.answer(&arguments).map(|answer| text_of(&answer))
    }

    pub(crate) fn point_the_reference(
        &self,
        reference: &str,
        object: &str,
    ) -> Result<(), DataDirectoryError> {
        self.answer(&["update-ref", reference, object])?;
        Ok(())
    }

    fn fill_the_index(
        &self,
        files: &BTreeMap<PathBuf, CommittedFile>,
    ) -> Result<(), DataDirectoryError> {
        let mut index = Vec::new();
        for (path, CommittedFile { mode, object }) in files {
            index.extend_from_slice(format!("{mode} {object}\t").as_bytes());
            index.extend_from_slice(path.as_os_str().as_bytes());
            index.push(0);
        }
        self.answer(&["read-tree", "--empty"])?;
        self.answer_to(&index, &["update-index", "-z", "--index-info"])?;
        Ok(())
    }

    fn answer_to(&self, input: &[u8], arguments: &[&str]) -> Result<Vec<u8>, DataDirectoryError> {
        let (output, ()) = self.run(arguments, |git| git.write_all(input))?;
        if !output.status.success() {
            return Err(self.failure_of(arguments, &output));
        }
        Ok(output.stdout)
    }

    fn run<Fed: Send>(
        &self,
        arguments: &[&str],
        feed: impl FnOnce(&mut PipeWriter) -> io::Result<Fed> + Send,
    ) -> Result<(Output, Fed), DataDirectoryError> {
        let (input_of_git, mut feeding_end) =
            io::pipe().map_err(DataDirectoryError::io(self.root))?;
        let running_git = Command::new("git")
            .arg("-C")
            .arg(self.root)
            .args(SETTINGS_INDEPENDENT_OF_THE_USER)
            .args(arguments)
            .envs(self.index.map(|index| (VARIABLE_WITH_THE_INDEX, index)))
            .stdin(input_of_git)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| DataDirectoryError::GitNotStarted { source })?;
        let (output, fed) = thread::scope(|scope| {
            let feeding = scope.spawn(move || feed(&mut feeding_end));
            let output = running_git.wait_with_output();
            let fed = feeding
                .join()
                .unwrap_or_else(|panic| panic::resume_unwind(panic));
            (output, fed)
        });
        let output = output.map_err(DataDirectoryError::io(self.root))?;
        match fed {
            Ok(fed) => Ok((output, fed)),
            Err(source) if source.kind() == io::ErrorKind::BrokenPipe => {
                Err(self.failure_of(arguments, &output))
            }
            Err(source) => Err(DataDirectoryError::io(self.root)(source)),
        }
    }

    fn failure_of(&self, arguments: &[&str], output: &Output) -> DataDirectoryError {
        DataDirectoryError::GitFailed {
            arguments: arguments.join(" "),
            directory: self.root.to_owned(),
            output: text_of(&output.stderr),
        }
    }

    fn not_understood(&self, arguments: &[&str]) -> DataDirectoryError {
        DataDirectoryError::GitAnswerNotUnderstood {
            arguments: arguments.join(" "),
            directory: self.root.to_owned(),
        }
    }
}

fn names_of(objects: &BTreeSet<&str>) -> String {
    objects.iter().map(|object| format!("{object}\n")).collect()
}

fn listed_file(line: &[u8]) -> Option<(PathBuf, CommittedFile)> {
    let (description, path) = split_at_the_first(b'\t', line)?;
    let mut words = str::from_utf8(description).ok()?.split(' ');
    let (mode, _kind, object) = (words.next()?, words.next()?, words.next()?);
    let file = CommittedFile {
        mode: mode.to_owned(),
        object: object.to_owned(),
    };
    Some((composed(Path::new(OsStr::from_bytes(path))), file))
}

type NamedContent<'answer> = (String, &'answer [u8]);

fn next_object(answer: &[u8]) -> Option<(Option<NamedContent<'_>>, &[u8])> {
    let (description, rest) = split_at_the_first(b'\n', answer)?;
    let mut words = str::from_utf8(description).ok()?.split(' ');
    let (object, _kind_or_missing) = (words.next()?, words.next()?);
    let Some(length) = words.next() else {
        return Some((None, rest));
    };
    let (content, rest) = rest.split_at_checked(length.parse().ok()?)?;
    Some((
        Some((object.to_owned(), content)),
        rest.strip_prefix(b"\n")?,
    ))
}

fn split_at_the_first(separator: u8, bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let position = bytes.iter().position(|byte| *byte == separator)?;
    Some((&bytes[..position], &bytes[position + 1..]))
}

fn text_of(printed: &[u8]) -> String {
    String::from_utf8_lossy(printed).trim().to_owned()
}
