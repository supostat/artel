#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;

use artel_fake_agent::workspace_binary;
use artel_proto::VARIABLE_WITH_THE_NAME_OF_THE_AGENT;

use crate::task_stage::TaskStage;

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
    let Output {
        status,
        stdout,
        stderr,
    } = Command::new(env!("CARGO_BIN_EXE_artel"))
        .arg("--config-dir")
        .arg(stage.stage.config_directory())
        .args(arguments)
        .env("HOME", stage.stage.home_directory())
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
