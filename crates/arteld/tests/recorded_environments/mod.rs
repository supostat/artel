#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;

use crate::task_stage::TaskStage;

const VARIABLES_OF_THE_SHELL_ITSELF: [&str; 4] = ["PWD", "OLDPWD", "SHLVL", "_"];
const BEGINNING_OF_A_RECORD: &str = "environments-";

pub fn write_the_program_that_records_its_environment(stage: &TaskStage) {
    stage.stage.write_program(
        "record-environment",
        &format!(
            "env > \"$(mktemp '{}/{BEGINNING_OF_A_RECORD}'\"$1\"'.XXXXXX')\"",
            stage.root().display()
        ),
    );
}

pub fn recorded_environments(stage: &TaskStage) -> Vec<(String, BTreeMap<String, String>)> {
    let mut environments: Vec<(String, BTreeMap<String, String>)> = fs::read_dir(stage.root())
        .unwrap()
        .filter_map(|entry| {
            let entry = entry.unwrap();
            let file_name = entry.file_name().into_string().unwrap();
            let (command, _) = file_name
                .strip_prefix(BEGINNING_OF_A_RECORD)?
                .split_once('.')?;
            let variables = fs::read_to_string(entry.path())
                .unwrap()
                .lines()
                .map(|line| line.split_once('=').unwrap())
                .filter(|(name, _)| !VARIABLES_OF_THE_SHELL_ITSELF.contains(name))
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .collect();
            Some((command.to_owned(), variables))
        })
        .collect();
    environments.sort();
    environments
}
