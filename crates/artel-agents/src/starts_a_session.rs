use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};

use nix::unistd::setsid;

use super::SessionLeader;

pub trait StartsASession {
    type Child;

    fn start_a_session(self) -> io::Result<(SessionLeader, Self::Child)>;
}

impl StartsASession for Command {
    type Child = Child;

    fn start_a_session(mut self) -> io::Result<(SessionLeader, Child)> {
        lead_a_session_of_its_own(&mut self);
        let child = self.spawn()?;
        Ok((SessionLeader::with_pid(child.id()), child))
    }
}

impl StartsASession for tokio::process::Command {
    type Child = tokio::process::Child;

    fn start_a_session(mut self) -> io::Result<(SessionLeader, tokio::process::Child)> {
        lead_a_session_of_its_own(self.as_std_mut());
        let child = self.spawn()?;
        let Some(pid) = child.id() else {
            return Err(io::Error::other("the process has no pid"));
        };
        Ok((SessionLeader::with_pid(pid), child))
    }
}

fn lead_a_session_of_its_own(command: &mut Command) {
    let call_that_is_safe_between_fork_and_exec = || {
        setsid()?;
        Ok(())
    };
    unsafe { command.pre_exec(call_that_is_safe_between_fork_and_exec) };
}
