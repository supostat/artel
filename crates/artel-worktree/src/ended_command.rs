use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

use super::{CommandOutput, ScriptWatch};

const OWN_PROCESS_GROUP: i32 = 0;

pub(crate) struct EndedCommand {
    pub(crate) exit_code: Option<i32>,
    pub(crate) output: String,
}

impl EndedCommand {
    pub(crate) fn of(command: &mut Command, watch: &impl ScriptWatch) -> io::Result<Self> {
        let output = CommandOutput::new()?;
        let mut running_command = command
            .process_group(OWN_PROCESS_GROUP)
            .stdin(Stdio::null())
            .stdout(output.writer()?)
            .stderr(output.writer()?)
            .spawn()?;
        watch.command_started(running_command.id());
        let exit_status = running_command.wait();
        watch.command_ended();
        Ok(Self {
            exit_code: exit_status?.code(),
            output: output.written_so_far()?,
        })
    }
}
