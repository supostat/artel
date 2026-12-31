use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::process::{self, Command, ExitCode};

use artel_core::daemon_record::{KeeperNote, KeeperNotes};
use artel_proto::TaskAddress;
use nix::sys::signal::SigSet;
use rustix::io::retry_on_intr;
use rustix::process::{Pid, WaitOptions, getpid, wait};
use rustix::stdio::{dup2_stderr, dup2_stdin, dup2_stdout};

use super::agent_keeper_error::AgentKeeperError;
use super::left_descendants::keep_those_left_to_this_process;
use super::process_start_time::start_time_of_process;
use super::process_tree::end_the_family_around;

const NOWHERE: &str = "/dev/null";
const VARIABLE_THAT_MACOS_ADDS_TO_THE_KEEPER: &str = "__CF_USER_TEXT_ENCODING";

pub struct AgentKeeper {
    pub notes: KeeperNotes,
    pub task: TaskAddress,
    pub agent: String,
    pub program: OsString,
    pub arguments: Vec<OsString>,
    pub arguments_of_the_replacement: Option<Vec<OsString>>,
}

impl AgentKeeper {
    pub fn keep(self) -> ExitCode {
        match self.keep_the_agent_to_its_end() {
            Ok(()) => ExitCode::SUCCESS,
            Err(failure) => {
                eprintln!("{failure}");
                ExitCode::FAILURE
            }
        }
    }

    fn keep_the_agent_to_its_end(&self) -> Result<(), AgentKeeperError> {
        keep_those_left_to_this_process(self.arguments_of_the_replacement.as_deref())
            .map_err(|source| AgentKeeperError::DescendantsNotKept { source })?;
        let nowhere = File::options()
            .read(true)
            .write(true)
            .open(NOWHERE)
            .map_err(|source| AgentKeeperError::NotAside { source })?;
        let note = self.written_note()?;
        let kept = self.start_the_agent(&nowhere).map(reap_until_the_end_of);
        end_the_family_around(getpid());
        reap_until_no_child_is_left();
        let _a_note_left_behind_tells_of_a_lost_keeper = self.notes.remove(&note);
        kept
    }

    fn written_note(&self) -> Result<KeeperNote, AgentKeeperError> {
        let pid = process::id();
        let note = KeeperNote {
            pid,
            started_at: start_time_of_process(pid).ok_or(AgentKeeperError::StartTimeUnknown)?,
            task: self.task.clone(),
            agent: self.agent.clone(),
        };
        self.notes
            .write(&note)
            .map_err(|source| AgentKeeperError::NoteNotWritten { source })?;
        Ok(note)
    }

    fn start_the_agent(&self, nowhere: &File) -> Result<Pid, AgentKeeperError> {
        let agent = Command::new(&self.program)
            .args(&self.arguments)
            .env_remove(VARIABLE_THAT_MACOS_ADDS_TO_THE_KEEPER)
            .spawn()
            .map_err(|source| AgentKeeperError::AgentNotStarted {
                program: self.program.to_string_lossy().into_owned(),
                source,
            })?;
        outlive_the_signals_to_the_group()
            .and_then(|()| leave_the_streams_to_the_agent(nowhere))
            .map_err(|source| AgentKeeperError::NotAside { source })?;
        Ok(Pid::from_child(&agent))
    }
}

fn outlive_the_signals_to_the_group() -> io::Result<()> {
    SigSet::all().thread_block()?;
    Ok(())
}

fn leave_the_streams_to_the_agent(nowhere: &File) -> io::Result<()> {
    dup2_stdin(nowhere)?;
    dup2_stdout(nowhere)?;
    dup2_stderr(nowhere)?;
    Ok(())
}

fn reap_until_the_end_of(agent: Pid) {
    while reaped_child().is_some_and(|child| child != agent) {}
}

fn reap_until_no_child_is_left() {
    while reaped_child().is_some() {}
}

fn reaped_child() -> Option<Pid> {
    let (child, _exit_is_of_no_interest) = retry_on_intr(|| wait(WaitOptions::empty()))
        .ok()
        .flatten()?;
    Some(child)
}
