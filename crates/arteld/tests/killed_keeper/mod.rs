#![allow(dead_code)]

use std::process::Command;

use artel_core::daemon_record::{KeeperNote, KeeperNotes};
use rustix::process::{Pid, Signal, kill_process};

use crate::task_stage::TaskStage;

pub fn keeper_notes_of(stage: &TaskStage) -> KeeperNotes {
    stage.stage.daemon_record().keeper_notes()
}

pub fn only_note_on(stage: &TaskStage) -> KeeperNote {
    let notes = keeper_notes_of(stage).read().unwrap();
    let [note] = &notes[..] else {
        panic!("one keeper is noted: {notes:#?}");
    };
    note.clone()
}

pub fn kill_the_keeper(note: &KeeperNote) {
    kill(note.pid);
}

pub fn kill(pid: u32) {
    let process = Pid::from_raw(i32::try_from(pid).unwrap()).unwrap();
    kill_process(process, Signal::KILL).unwrap();
}

pub fn has_ended(pid: u32) -> bool {
    let state = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap()
        .stdout;
    state.is_empty() || state.starts_with(b"Z")
}
