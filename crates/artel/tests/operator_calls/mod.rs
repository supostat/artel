#![allow(dead_code)]

use std::fs;
use std::path::Path;

use crate::daemon_stage::DaemonStage;
use crate::task_stage::wait_until;

const CALLS_DIRECTORY: &str = "calls";

#[derive(Debug, PartialEq, Eq)]
pub struct OperatorCall {
    pub exit_code: String,
    pub printed: String,
}

impl OperatorCall {
    pub fn refused_because(what_arteld_knows: &str) -> Self {
        Self {
            exit_code: "1\n".to_owned(),
            printed: format!(
                "artel: arteld refused: {what_arteld_knows}: only the human operates artel\n"
            ),
        }
    }

    pub fn refused_beside_the_unverified_journal_that_names(leader: u32) -> Self {
        Self {
            exit_code: "1\n".to_owned(),
            printed: format!(
                "artel: arteld refused: process {leader}, named in the unverified journal of \
                 project `web`, started this command: only the human operates artel. If this \
                 process is your terminal, its line is forged: answer from another one\n"
            ),
        }
    }

    pub fn refused_for_its_lowered_priority() -> Self {
        Self {
            exit_code: "1\n".to_owned(),
            printed: "artel: arteld refused: this command runs with the lowered priority that \
                      arteld gives to everything it starts: only the human operates artel. \
                      If this is your terminal, open another one\n"
                .to_owned(),
        }
    }

    pub fn named(caller: &DaemonStage, name: &str) -> Self {
        let exit_code = caller
            .root()
            .join(CALLS_DIRECTORY)
            .join(format!("{name}.exit-code"));
        wait_until(&format!("the end of the call `{name}`"), || {
            is_whole(&exit_code)
        });
        Self {
            printed: fs::read_to_string(exit_code.with_extension("printed")).unwrap(),
            exit_code: fs::read_to_string(exit_code).unwrap(),
        }
    }
}

pub fn write_the_programs_of_the_caller(caller: &DaemonStage, operated: &DaemonStage) {
    let root = caller.root();
    let calls = root.join(CALLS_DIRECTORY);
    fs::create_dir_all(&calls).unwrap();
    caller.write_program(
        "call-artel",
        &format!(
            "call='{calls}'/$1\n\
             shift\n\
             HOME=/nowhere '{artel}' --config-dir '{config}' \"$@\" > \"$call.printed\" 2>&1\n\
             echo $? > \"$call.exit-code\"",
            calls = calls.display(),
            artel = env!("CARGO_BIN_EXE_artel"),
            config = operated.config_directory().display(),
        ),
    );
    caller.write_program(
        "wait-for",
        &format!(
            "until test -e '{root}'/\"$1\"; do\n\
             \ttest -d '{root}' || exit 1\n\
             \tsleep 0.05\n\
             done",
            root = root.display(),
        ),
    );
}

pub fn let_go(caller: &DaemonStage, awaited: &str) {
    fs::write(caller.root().join(awaited), "").unwrap();
}

pub fn pid_written_by(caller: &DaemonStage, name: &str) -> u32 {
    let pid_file = caller.root().join(format!("{name}.pid"));
    wait_until(&format!("the pid of `{name}`"), || is_whole(&pid_file));
    fs::read_to_string(pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

fn is_whole(file: &Path) -> bool {
    fs::read_to_string(file).is_ok_and(|written| written.ends_with('\n'))
}
