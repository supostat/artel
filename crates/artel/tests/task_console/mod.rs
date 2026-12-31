#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;
use std::{fs, iter};

use artel_fake_agent::workspace_binary;
use artel_proto::{Event, VARIABLE_WITH_THE_NAME_OF_THE_AGENT};

use crate::daemon_stage::{DaemonStage, git, write};
use crate::task_stage::{TaskStage, attentions_raised};

pub const TASK: &str = "web/1";

const BRANCH_OF_THE_TASK: &str = "task/1-add-the-cursor";

pub struct Printed {
    pub exit_code: Option<i32>,
    pub output: String,
    pub errors: String,
}

pub fn arteld() -> &'static Path {
    static ARTELD: OnceLock<PathBuf> = OnceLock::new();
    ARTELD.get_or_init(|| workspace_binary("arteld", "arteld").unwrap())
}

pub fn artel(stage: &TaskStage, arguments: &[&str]) -> Printed {
    artel_beside(&stage.stage, arguments)
}

pub fn artel_beside(stage: &DaemonStage, arguments: &[&str]) -> Printed {
    let Output {
        status,
        stdout,
        stderr,
    } = Command::new(env!("CARGO_BIN_EXE_artel"))
        .arg("--config-dir")
        .arg(stage.config_directory())
        .args(arguments)
        .env("HOME", stage.home_directory())
        .env_remove(VARIABLE_WITH_THE_NAME_OF_THE_AGENT)
        .current_dir(stage.root())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Printed {
        exit_code: status.code(),
        output: String::from_utf8(stdout).unwrap(),
        errors: String::from_utf8(stderr).unwrap(),
    }
}

pub fn printed_by(stage: &TaskStage, arguments: &[&str]) -> String {
    let printed = artel(stage, arguments);
    assert_eq!(
        (printed.exit_code, printed.errors.as_str()),
        (Some(0), ""),
        "artel {arguments:?} failed"
    );
    printed.output
}

pub fn assert_refused(printed: &Printed, reason: &str) {
    assert_eq!(printed.errors, format!("artel: arteld refused: {reason}\n"));
    assert_eq!(printed.output, "");
    assert_eq!(printed.exit_code, Some(1));
}

pub fn number_of_the_last_attention(events: &[Event], reason: &str) -> u64 {
    attentions_raised(events, reason)
        .last()
        .unwrap()
        .sequence_number
}

pub fn answer(stage: &TaskStage, attention: u64, option: &str) -> String {
    answer_about(stage, TASK, &attention.to_string(), option)
}

pub fn answer_about(stage: &TaskStage, subject: &str, item: &str, option: &str) -> String {
    printed_by(
        stage,
        &["attention", "answer", subject, item, "--option", option],
    )
}

pub fn item_about_the_settings(stage: &TaskStage) -> String {
    item_in(&printed_by(stage, &["attention", "list"]), "settings")
}

pub fn item_in(listed: &str, subject: &str) -> String {
    listed
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{subject}\titem ")))
        .and_then(|line| line.split('\t').next())
        .unwrap_or_else(|| panic!("arteld asks nothing about `{subject}`: {listed}"))
        .to_owned()
}

pub fn warning_about_another_data_directory(stage: &DaemonStage, configured: &str) -> String {
    format!(
        "artel: warning: by the shared config the data directory is {configured}, \
         but arteld keeps its data in {}: looking for arteld there\n",
        stage.data_directory().display()
    )
}

pub fn answer_about_the_settings(stage: &TaskStage, item: &str, option: &str) -> String {
    answer_about(stage, "settings", item, option)
}

pub fn accept_the_changed_files(stage: &TaskStage) {
    let item = item_about_the_settings(stage);
    answer_about_the_settings(stage, &item, "accept");
}

pub fn leave_the_project_out_of_the_config(stage: &TaskStage) {
    let config = stage.stage.shared_config();
    let (config_without_the_project, _) = config.split_once("[projects.web]").unwrap();
    write(
        &stage.stage.shared_config_file(),
        config_without_the_project,
    );
    accept_the_changed_files(stage);
}

pub fn question_about_the_unrecorded_settings(
    stage: &DaemonStage,
    data_directory: &Path,
    item: &str,
    paths_in_the_data_directory: &[&str],
) -> String {
    let shared_config = stage.shared_config_file();
    let files: Vec<(&str, PathBuf)> =
        iter::once((shared_config.to_str().unwrap(), shared_config.clone()))
            .chain(
                paths_in_the_data_directory
                    .iter()
                    .map(|path| (*path, data_directory.join(path))),
            )
            .collect();
    let names: String = files
        .iter()
        .map(|(name, _)| format!("\toutput\tadded {name}\n"))
        .collect();
    let contents: String = files
        .iter()
        .map(|(name, file)| {
            let content = fs::read_to_string(file).unwrap();
            let lines: String = content
                .lines()
                .map(|line| format!("\toutput\t+{line}\n"))
                .collect();
            let count = content.lines().count();
            format!("\toutput\t{name}\n\toutput\t@@ -0,0 +1,{count} @@\n{lines}")
        })
        .collect();
    format!(
        "settings\titem {item}\tunaccepted_files\t\
         arteld has no record of the settings you accepted, so the shared config and the \
         files with settings in the data directory {} are shown whole. \
         They have no force until you answer. Every project waits for the answer. \
         Do you accept the files as they are now?\n\
         \toption accept\tAccept the settings\n\
         {names}{contents}",
        data_directory.display()
    )
}

pub fn lines_of_the_branch_with_commits(stage: &TaskStage, subjects: &[&str]) -> String {
    let commits = git(
        &stage.repository(),
        &[
            "rev-list",
            "--reverse",
            &format!("main..{BRANCH_OF_THE_TASK}"),
        ],
    );
    let commits: Vec<&str> = commits.lines().collect();
    assert_eq!(commits.len(), subjects.len(), "commits: {commits:#?}");
    let lines_of_the_commits: String = commits
        .iter()
        .zip(subjects)
        .map(|(commit, subject)| format!("commit\t{commit}\tAgent\t{subject}\n"))
        .collect();
    format!(
        "branch\t{BRANCH_OF_THE_TASK}\tcommits {}\n{lines_of_the_commits}",
        commits.len()
    )
}
