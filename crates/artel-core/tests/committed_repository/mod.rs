#![allow(dead_code)]

use std::collections::BTreeMap;
use std::convert::Infallible;

use artel_core::readiness::{CommittedFiles, FoundCommands, InstructionFile, ProjectGates};

pub fn committed(files: &[(&str, &str)]) -> CommittedFiles {
    let texts: BTreeMap<&str, &str> = files.iter().copied().collect();
    let paths = texts.keys().map(|path| (*path).to_owned()).collect();
    CommittedFiles::read(paths, |path| {
        Ok::<_, Infallible>(texts.get(path).map(|text| (*text).to_owned()))
    })
    .unwrap()
}

pub fn found_in(files: &[(&str, &str)]) -> FoundCommands {
    FoundCommands::search(&committed(files), ProjectGates::default())
}

pub fn gate_of(found_commands: &FoundCommands) -> Vec<&str> {
    found_commands
        .gate()
        .iter()
        .map(|found| found.command.as_str())
        .collect()
}

pub fn instructions(path: &str, text: &str) -> InstructionFile {
    InstructionFile {
        path: path.to_owned(),
        text: text.to_owned(),
        is_in_git: true,
    }
}
