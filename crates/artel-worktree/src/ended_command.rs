use std::io;
use std::process::{Command, Stdio};

use super::{CommandOutput, ScriptWatch};

pub(crate) struct EndedCommand {
    pub(crate) exit_code: Option<i32>,
    pub(crate) output: String,
}

impl EndedCommand {
    pub(crate) fn of(mut command: Command, watch: &impl ScriptWatch) -> io::Result<Self> {
        let output = CommandOutput::new()?;
        command
            .stdin(Stdio::null())
            .stdout(output.writer()?)
            .stderr(output.writer()?);
        let mut running_command = watch.start_command(command)?;
        let exit_status = running_command.wait();
        watch.command_ended();
        Ok(Self {
            exit_code: exit_status?.code(),
            output: output.written_so_far()?,
        })
    }
}
