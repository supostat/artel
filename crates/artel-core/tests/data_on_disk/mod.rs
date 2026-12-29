#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use artel_core::data_directory::{AcceptedFiles, DataDirectory};
use tempfile::TempDir;

const LONGEST_WAIT: Duration = Duration::from_secs(30);

pub struct DataOnDisk {
    _temporary_directory: TempDir,
    pub data_directory: DataDirectory,
}

impl DataOnDisk {
    pub fn initialize() -> Self {
        let temporary_directory = tempfile::tempdir().unwrap();
        Self {
            data_directory: DataDirectory::initialize(temporary_directory.path().join("data"))
                .unwrap(),
            _temporary_directory: temporary_directory,
        }
    }

    pub fn path(&self, path_in_the_data_directory: &str) -> PathBuf {
        self.data_directory.root().join(path_in_the_data_directory)
    }

    pub fn write(&self, path_in_the_data_directory: &str, content: impl AsRef<[u8]>) {
        let path = self.path(path_in_the_data_directory);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    pub fn put_a_fifo_at(&self, path_in_the_data_directory: &str) {
        make_fifo(&self.path(path_in_the_data_directory));
    }

    pub fn accepted_files(&self) -> AcceptedFiles {
        let data_directory = self.data_directory.clone();
        without_hanging(move || AcceptedFiles::taken_from_the_disk(&data_directory).unwrap())
    }

    pub fn git(&self, arguments: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(self.data_directory.root())
            .args([
                "-c",
                "user.name=Somebody",
                "-c",
                "user.email=somebody@example.com",
            ])
            .args(arguments)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .unwrap()
            .trim_end()
            .to_owned()
    }
}

pub fn make_fifo(path: &Path) {
    let status = Command::new("mkfifo").arg(path).status().unwrap();
    assert!(status.success());
}

pub fn paths_changed_since(accepted_files: &AcceptedFiles) -> Vec<String> {
    let accepted_files = accepted_files.clone();
    without_hanging(move || {
        let found_files = accepted_files.found_on_the_disk().unwrap();
        accepted_files
            .paths_changed_in(&found_files)
            .into_iter()
            .map(|path| path.to_str().unwrap().to_owned())
            .collect()
    })
}

pub fn without_hanging<Answer: Send + 'static>(
    question: impl FnOnce() -> Answer + Send + 'static,
) -> Answer {
    let (answers, answer) = mpsc::channel();
    let asking = thread::spawn(move || answers.send(question()));
    match answer.recv_timeout(LONGEST_WAIT) {
        Ok(answer) => answer,
        Err(mpsc::RecvTimeoutError::Timeout) => panic!("the look at the disk hangs"),
        Err(mpsc::RecvTimeoutError::Disconnected) => panic!("{:?}", asking.join().unwrap_err()),
    }
}
