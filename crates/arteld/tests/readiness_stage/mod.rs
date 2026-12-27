#![allow(dead_code)]

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use artel_proto::{
    CheckKind, CheckStage, CheckedCopy, CopyProblem, EventKind, OperatorClient,
    ReadinessCancellation, ReadinessReport,
};

use crate::daemon_stage::{git, write};
use crate::task_client::soon;
use crate::task_stage::{PROJECT, TaskStage, events_named, process_is_alive, wait_until};

const FILES_OF_GIT: [&str; 4] = ["config", "HEAD", "index", "info/exclude"];

pub struct ReadinessStage {
    pub tasks: TaskStage,
}

#[derive(Debug, PartialEq)]
pub struct RepositoryTraces {
    files_of_git: Vec<Vec<u8>>,
    references: String,
    worktrees: String,
    has_records_of_worktrees: bool,
    status: String,
}

impl ReadinessStage {
    pub fn new() -> Self {
        let stage = Self {
            tasks: TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "hold"),
        };
        let root = stage.tasks.root().display().to_string();
        stage.write_program(
            "note",
            &format!(
                "echo \"$* in $(basename \"$PWD\") of $(ls .. | tr '\\n' ' ')\" >> '{root}/notes'"
            ),
        );
        stage.write_program(
            "hold",
            &format!(
                "note \"hold $1\"\nwhile [ -d '{root}' ] && [ ! -e '{root}/released-'\"$1\" ]; do sleep 0.02; done"
            ),
        );
        stage.write_program(
            "hang",
            &format!(
                "exec bash -c 'set -m; sleep 600 & echo $! > \"{root}/child.pid\"; note hang; wait'"
            ),
        );
        stage
    }

    pub fn write_program(&self, name: &str, script: &str) {
        let program = self.tasks.stage.programs_directory().join(name);
        write(&program, &format!("#!/bin/sh\n{script}\n"));
        fs::set_permissions(&program, Permissions::from_mode(0o755)).unwrap();
    }

    pub fn describe_the_gate(&self, commands: &[&str]) {
        self.tasks.stage.write_into_data_directory(
            &format!("projects/{PROJECT}/workflows/checked.toml"),
            &format!(
                "name = \"checked\"\n\n[[step]]\nid = \"implement\"\ninstruction = \"Implement.\"\ngate = {commands:?}\n"
            ),
        );
    }

    pub fn release(&self, name: &str) {
        write(&self.tasks.root().join(format!("released-{name}")), "");
    }

    pub fn notes(&self) -> Vec<String> {
        fs::read_to_string(self.tasks.root().join("notes"))
            .unwrap_or_default()
            .lines()
            .map(|line| line.trim_end().to_owned())
            .collect()
    }

    pub fn wait_for_the_note(&self, beginning: &str) {
        wait_until(&format!("note `{beginning}`"), || {
            self.notes().iter().any(|note| note.starts_with(beginning))
        });
    }

    pub fn wait_for(&self, count: usize, kind_name: &str) {
        wait_until(&format!("event `{kind_name}` number {count}"), || {
            events_named(&self.tasks.events(), kind_name).len() >= count
        });
    }

    pub async fn report_of_a_new_check(&self, client: &mut OperatorClient) -> ReadinessReport {
        let finished_earlier = events_named(&self.tasks.events(), "readiness_finished").len();
        soon(client.check_project(PROJECT)).await.unwrap();
        self.wait_for(finished_earlier + 1, "readiness_finished");
        soon(client.project_readiness(PROJECT)).await.unwrap()
    }

    pub fn directory_of_the_copies(&self) -> PathBuf {
        self.tasks
            .stage
            .data_directory()
            .join("projects")
            .join(PROJECT)
            .join("worktrees")
    }

    pub fn copies_on_the_disk(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.directory_of_the_copies()) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    pub fn traces(&self) -> RepositoryTraces {
        let repository = self.tasks.repository();
        let git_directory = repository.join(".git");
        let status = git(&repository, &["status", "--porcelain"]);
        RepositoryTraces {
            files_of_git: FILES_OF_GIT
                .iter()
                .map(|file| fs::read(git_directory.join(file)).unwrap())
                .collect(),
            references: git(&repository, &["for-each-ref"]),
            worktrees: git(&repository, &["worktree", "list", "--porcelain"]),
            has_records_of_worktrees: git_directory.join("worktrees").exists(),
            status,
        }
    }

    pub fn stages(&self) -> Vec<(CheckedCopy, CheckStage)> {
        self.tasks
            .events()
            .into_iter()
            .filter_map(|event| match event.occurrence.kind {
                EventKind::ReadinessStageStarted { copy, stage } => Some((copy, stage)),
                _ => None,
            })
            .collect()
    }

    pub fn started_commands(&self) -> Vec<(String, u32)> {
        self.tasks
            .events()
            .into_iter()
            .filter_map(|event| match event.occurrence.kind {
                EventKind::CheckCommandStarted {
                    check: CheckKind::Readiness,
                    command,
                    pid,
                    ..
                } => Some((command, pid)),
                _ => None,
            })
            .collect()
    }

    pub fn cancellations(&self) -> Vec<(ReadinessCancellation, Vec<CopyProblem>)> {
        self.tasks
            .events()
            .into_iter()
            .filter_map(|event| match event.occurrence.kind {
                EventKind::ReadinessCancelled {
                    reason,
                    copy_problems,
                } => Some((reason, copy_problems)),
                _ => None,
            })
            .collect()
    }

    pub fn processes_of_the_hanging_command(&self) -> [u32; 2] {
        self.wait_for_the_note("hang");
        let shell = self
            .started_commands()
            .into_iter()
            .rfind(|(command, _)| command == "hang")
            .map(|(_, pid)| pid)
            .expect("the hanging command is recorded");
        let child = fs::read_to_string(self.tasks.root().join("child.pid"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        [shell, child]
    }

    pub fn wait_for_the_end_of(&self, processes: [u32; 2]) {
        wait_until("the processes of the command to end", || {
            processes.iter().all(|pid| !process_is_alive(*pid))
        });
    }
}
