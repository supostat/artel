#![allow(dead_code)]

mod place;
pub mod raw_connection;

use std::env;
use std::ffi::OsString;
use std::fs::{self, Permissions};
use std::io::Read;
use std::iter;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Once;
use std::thread;
use std::time::{Duration, Instant};

use artel_core::daemon_record::{AcceptedSettings, DaemonRecord};
use artel_core::data_directory::{AcceptedFiles, DataDirectory, ProjectDirectory};
use artel_core::journal::Journal;
use artel_core::settings::{SharedConfig, SharedSettings};
use artel_proto::{Event, EventKind};
use jiff::Timestamp;
use rustix::process::{Pid, Signal, kill_process};
use tempfile::TempDir;

pub use place::Place;

pub const LONGEST_WAIT: Duration = Duration::from_secs(60);

const DIRECTORY_WITH_A_SHORT_PATH: &str = "/tmp";
const PAUSE_BETWEEN_LOOKS: Duration = Duration::from_millis(20);

pub struct DaemonStage {
    arteld: PathBuf,
    added_niceness: i32,
    temporary_directory: TempDir,
    acceptance_before_the_first_start: Once,
}

pub struct RunningDaemon {
    process: Child,
}

pub struct DaemonExit {
    pub status: ExitStatus,
    pub printed_errors: String,
}

impl DaemonStage {
    pub fn new(arteld: impl Into<PathBuf>) -> Self {
        let stage = Self {
            arteld: arteld.into(),
            added_niceness: Place::added_niceness(),
            temporary_directory: tempfile::Builder::new()
                .prefix("artel-")
                .tempdir_in(DIRECTORY_WITH_A_SHORT_PATH)
                .unwrap(),
            acceptance_before_the_first_start: Once::new(),
        };
        stage.write_shared_config("");
        stage
    }

    pub fn where_nobody_accepted_the_settings(arteld: impl Into<PathBuf>) -> Self {
        let stage = Self::new(arteld);
        stage.acceptance_before_the_first_start.call_once(|| {});
        stage
    }

    fn accept_the_settings_on_the_disk(&self) {
        let shared_config = SharedConfig::on_the_disk(&self.config_directory());
        let Ok(settings) = SharedSettings::of(&shared_config, &self.home_directory()) else {
            return;
        };
        let data_directory = DataDirectory::initialize(settings.data_directory()).unwrap();
        let accepted_files = AcceptedFiles::taken_from_the_disk(&data_directory).unwrap();
        self.daemon_record()
            .keep_the_accepted_settings(&AcceptedSettings {
                accepted_at: Timestamp::now(),
                revision: accepted_files.revision().unwrap().commit().to_owned(),
                files_sha256: accepted_files.sha256(),
                shared_config_sha256: shared_config.sha256(),
            })
            .unwrap();
    }

    pub fn root(&self) -> PathBuf {
        self.temporary_directory.path().canonicalize().unwrap()
    }

    pub fn home_directory(&self) -> PathBuf {
        self.root().join("home")
    }

    pub fn config_directory(&self) -> PathBuf {
        self.root().join("config")
    }

    pub fn shared_config_file(&self) -> PathBuf {
        self.config_directory().join("config.toml")
    }

    pub fn data_directory(&self) -> PathBuf {
        self.root().join("data")
    }

    pub fn programs_directory(&self) -> PathBuf {
        self.root().join("programs")
    }

    pub fn write_program(&self, name: &str, script: &str) {
        let program = self.programs_directory().join(name);
        write(&program, &format!("#!/bin/sh\n{script}\n"));
        fs::set_permissions(&program, Permissions::from_mode(0o755)).unwrap();
    }

    pub fn operator_socket(&self) -> PathBuf {
        self.data_directory().join("run/operator.sock")
    }

    pub fn write_shared_config(&self, sections_after_the_data_directory: &str) {
        self.write_shared_config_with_data_in(
            &self.data_directory(),
            sections_after_the_data_directory,
        );
    }

    pub fn write_shared_config_with_data_in(
        &self,
        data_directory: &Path,
        sections_after_the_data_directory: &str,
    ) {
        write(
            &self.shared_config_file(),
            &format!("data_dir = {data_directory:?}\n{sections_after_the_data_directory}"),
        );
    }

    pub fn shared_config(&self) -> String {
        fs::read_to_string(self.shared_config_file()).unwrap()
    }

    pub fn start_daemon(&self) -> RunningDaemon {
        self.listening_daemon(self.daemon_process(), &self.operator_socket())
    }

    pub fn start_daemon_with_data_in(&self, data_directory: &Path) -> RunningDaemon {
        self.listening_daemon(
            self.daemon_process(),
            &DataDirectory::at(data_directory).operator_socket(),
        )
    }

    pub fn start_daemon_with_only(&self, variables: &[(&str, OsString)]) -> RunningDaemon {
        self.listening_daemon(
            self.daemon_process_with_only(variables),
            &self.operator_socket(),
        )
    }

    pub fn start_daemon_with_added_niceness(&self, added_niceness: i32) -> RunningDaemon {
        self.listening_daemon(
            self.daemon_process_with_added_niceness(added_niceness),
            &self.operator_socket(),
        )
    }

    fn listening_daemon(&self, mut process: Child, socket: &Path) -> RunningDaemon {
        let waiting_since = Instant::now();
        while UnixStream::connect(socket).is_err() {
            if let Some(status) = process.try_wait().unwrap() {
                panic!(
                    "arteld left with {status} before it listened: {}",
                    errors_printed_by(&mut process)
                );
            }
            assert!(
                waiting_since.elapsed() < LONGEST_WAIT,
                "arteld does not listen on {}",
                socket.display()
            );
            thread::sleep(PAUSE_BETWEEN_LOOKS);
        }
        RunningDaemon { process }
    }

    pub fn daemon_that_does_not_start(&self) -> DaemonExit {
        Self::exit_before_it_listens(self.daemon_process())
    }

    pub fn daemon_that_does_not_start_with_added_niceness(
        &self,
        added_niceness: i32,
    ) -> DaemonExit {
        Self::exit_before_it_listens(self.daemon_process_with_added_niceness(added_niceness))
    }

    fn exit_before_it_listens(mut process: Child) -> DaemonExit {
        let waiting_since = Instant::now();
        loop {
            if let Some(status) = process.try_wait().unwrap() {
                return DaemonExit {
                    status,
                    printed_errors: errors_printed_by(&mut process),
                };
            }
            if waiting_since.elapsed() >= LONGEST_WAIT {
                process.kill().unwrap();
                process.wait().unwrap();
                panic!("arteld was expected to refuse the start, but it keeps running");
            }
            thread::sleep(PAUSE_BETWEEN_LOOKS);
        }
    }

    pub fn repository(&self, directory_name: &str) -> PathBuf {
        let repository = self.root().join(directory_name);
        write(&repository.join("README.md"), "Demo\n");
        git(&repository, &["init", "--quiet", "--initial-branch=main"]);
        git(&repository, &["add", "--all"]);
        git(
            &repository,
            &["commit", "--quiet", "--message", "Start the project"],
        );
        repository
    }

    pub fn write_into_data_directory(&self, path_inside_data_directory: &str, contents: &str) {
        write(
            &self.data_directory().join(path_inside_data_directory),
            contents,
        );
    }

    pub fn data_revision(&self) -> String {
        git(&self.data_directory(), &["rev-parse", "HEAD"])
    }

    pub fn uncommitted_changes_of_data(&self) -> String {
        git(&self.data_directory(), &["status", "--porcelain"])
    }

    pub fn daemon_record(&self) -> DaemonRecord {
        DaemonRecord::read(&self.config_directory(), &self.home_directory()).unwrap()
    }

    pub fn file_with_the_mark(&self) -> PathBuf {
        self.daemon_record().directory().join("accepted-settings")
    }

    pub fn forget_the_daemon_record(&self) {
        fs::remove_dir_all(self.daemon_record().directory()).unwrap();
    }

    pub fn begin_journal_of(&self, project: &str) -> Journal {
        self.daemon_record()
            .keep_the_data_directory(&self.data_directory())
            .unwrap();
        Journal::begin(
            &self.project_directory(project),
            &self.daemon_record(),
            Timestamp::now(),
        )
        .unwrap()
    }

    pub fn open_journal_of(&self, project: &str) -> Journal {
        Journal::open(
            &self.project_directory(project),
            &self.daemon_record(),
            Timestamp::now(),
        )
        .unwrap()
    }

    fn project_directory(&self, project: &str) -> ProjectDirectory {
        DataDirectory::at(self.data_directory())
            .project_directory(project)
            .unwrap()
    }

    pub fn events_of(&self, project: &str) -> Vec<Event> {
        Self::events_kept_in(&self.data_directory(), project)
    }

    pub fn events_kept_in(data_directory: &Path, project: &str) -> Vec<Event> {
        let journal_directory = data_directory
            .join("projects")
            .join(project)
            .join("journal");
        let mut day_files: Vec<PathBuf> = fs::read_dir(&journal_directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|file| {
                file.extension()
                    .is_some_and(|extension| extension == "jsonl")
            })
            .collect();
        day_files.sort();
        day_files
            .iter()
            .flat_map(|day_file| {
                fs::read_to_string(day_file)
                    .unwrap()
                    .lines()
                    .map(|line| serde_json::from_str(line).unwrap())
                    .collect::<Vec<Event>>()
            })
            .collect()
    }

    pub fn kinds_of(&self, project: &str) -> Vec<EventKind> {
        self.events_of(project)
            .into_iter()
            .map(|event| event.occurrence.kind)
            .collect()
    }

    pub fn path_with_the_programs(&self) -> OsString {
        let path = env::var_os("PATH").unwrap();
        env::join_paths(iter::once(self.programs_directory()).chain(env::split_paths(&path)))
            .unwrap()
    }

    fn daemon_process(&self) -> Child {
        self.daemon_process_with_only(&self.variables_of_the_daemon())
    }

    fn daemon_process_with_only(&self, variables: &[(&str, OsString)]) -> Child {
        self.spawned(self.added_niceness, variables)
    }

    fn daemon_process_with_added_niceness(&self, added_niceness: i32) -> Child {
        self.spawned(added_niceness, &self.variables_of_the_daemon())
    }

    fn variables_of_the_daemon(&self) -> [(&'static str, OsString); 2] {
        [
            ("HOME", self.home_directory().into_os_string()),
            ("PATH", self.path_with_the_programs()),
        ]
    }

    fn command_with_added_niceness(&self, added_niceness: i32) -> Command {
        if added_niceness == 0 {
            return Command::new(&self.arteld);
        }
        let mut command = Command::new("nice");
        command
            .arg("-n")
            .arg(added_niceness.to_string())
            .arg(&self.arteld);
        command
    }

    fn spawned(&self, added_niceness: i32, variables: &[(&str, OsString)]) -> Child {
        self.acceptance_before_the_first_start
            .call_once(|| self.accept_the_settings_on_the_disk());
        self.command_with_added_niceness(added_niceness)
            .arg("--config-dir")
            .arg(self.config_directory())
            .env_clear()
            .envs(variables.iter().cloned())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }
}

impl RunningDaemon {
    pub fn pid(&self) -> u32 {
        self.process.id()
    }

    pub fn send(&self, signal: Signal) {
        kill_process(Pid::from_child(&self.process), signal).unwrap();
    }

    pub fn stop_with(self, signal: Signal) -> DaemonExit {
        self.send(signal);
        self.exit_in_time()
    }

    pub fn exit_in_time(mut self) -> DaemonExit {
        let waiting_since = Instant::now();
        loop {
            if let Some(status) = self.process.try_wait().unwrap() {
                return DaemonExit {
                    status,
                    printed_errors: errors_printed_by(&mut self.process),
                };
            }
            assert!(
                waiting_since.elapsed() < LONGEST_WAIT,
                "arteld keeps running"
            );
            thread::sleep(PAUSE_BETWEEN_LOOKS);
        }
    }

    pub fn stop(self) -> DaemonExit {
        let exit = self.stop_with(Signal::TERM);
        assert!(
            exit.status.success(),
            "arteld left with {}: {}",
            exit.status,
            exit.printed_errors
        );
        exit
    }
}

impl Drop for RunningDaemon {
    fn drop(&mut self) {
        if self.process.try_wait().unwrap().is_none() {
            self.process.kill().unwrap();
            self.process.wait().unwrap();
        }
    }
}

pub fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(arguments)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Demo Author")
        .env("GIT_AUTHOR_EMAIL", "author@example.com")
        .env("GIT_COMMITTER_NAME", "Demo Author")
        .env("GIT_COMMITTER_EMAIL", "author@example.com")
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

pub fn write(file: &Path, contents: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, contents).unwrap();
}

pub fn write_whole(file: &Path, contents: &str) {
    let half_written = file.with_extension("half");
    write(&half_written, contents);
    fs::rename(half_written, file).unwrap();
}

fn errors_printed_by(process: &mut Child) -> String {
    let mut printed_errors = String::new();
    process
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut printed_errors)
        .unwrap();
    printed_errors
}
