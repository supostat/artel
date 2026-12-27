use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Instant;

use artel_agents::start_time_of_process;
use artel_core::environment::ListedEnvironment;
use artel_worktree::CommandOutput;
use jiff::Timestamp;

use crate::finished_command::FinishedCommand;
use crate::printed_test_count::printed_test_count;
use crate::shell_result::ShellResult;
use crate::shell_stop::ShellStop;

const OWN_PROCESS_GROUP: i32 = 0;

pub struct ShellCommandRun<'run> {
    pub command: &'run str,
    pub directory: &'run Path,
    pub environment: &'run ListedEnvironment,
    pub deadline: Option<Instant>,
    pub prints_the_test_count: bool,
    pub stop: &'run Arc<ShellStop>,
}

impl ShellCommandRun<'_> {
    pub fn run(&self, tell_the_start: impl FnOnce(u32, Option<Timestamp>)) -> FinishedCommand {
        let started = Instant::now();
        let ShellResult {
            exit_code,
            tests,
            output,
        } = self
            .run_through_shell(tell_the_start)
            .unwrap_or_else(|failure| ShellResult {
                exit_code: None,
                tests: None,
                output: format!("the command could not run: {failure}\n"),
            });
        let duration = started.elapsed();
        let timed_out = exit_code.is_none() && self.stop.time_is_up();
        let is_stopped_by_the_human = self.stop.is_requested() && !timed_out;
        let hint = if exit_code == Some(0) || is_stopped_by_the_human {
            None
        } else {
            self.environment
                .hint_after_a_failure(&format!("{}\n{output}", self.command))
        };
        FinishedCommand {
            command: self.command.to_owned(),
            exit_code,
            timed_out,
            tests,
            duration_milliseconds: u64::try_from(duration.as_millis()).unwrap_or(u64::MAX),
            printed: output,
            hint,
        }
    }

    fn run_through_shell(
        &self,
        tell_the_start: impl FnOnce(u32, Option<Timestamp>),
    ) -> io::Result<ShellResult> {
        let output = CommandOutput::new()?;
        let separate_errors = if self.prints_the_test_count {
            Some(CommandOutput::new()?)
        } else {
            None
        };
        let mut running_command = Command::new("sh")
            .arg("-c")
            .arg(self.command)
            .env_clear()
            .envs(self.environment.variables())
            .current_dir(self.directory)
            .process_group(OWN_PROCESS_GROUP)
            .stdin(Stdio::null())
            .stdout(output.writer()?)
            .stderr(separate_errors.as_ref().unwrap_or(&output).writer()?)
            .spawn()?;
        let pid = running_command.id();
        self.stop.watch(pid, self.deadline);
        tell_the_start(pid, start_time_of_process(pid));
        let exit_status = running_command.wait();
        self.stop.forget_the_shell();
        let exit_code = exit_status?.code();
        let mut output = output.written_so_far()?;
        let tests = match &separate_errors {
            Some(_) if exit_code == Some(0) => printed_test_count(&output),
            _ => None,
        };
        if let Some(errors) = separate_errors {
            output.push_str(&errors.written_so_far()?);
        }
        Ok(ShellResult {
            exit_code,
            tests,
            output,
        })
    }
}
