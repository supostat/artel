use artel_core::environment::{ListedEnvironment, output_with_a_hint};
use artel_worktree::{CopyError, ScriptWatch, TaskCopy};

pub struct FinishedCopyScript {
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub output: String,
}

impl FinishedCopyScript {
    pub fn of(
        copy: &TaskCopy,
        commands: &[String],
        environment: &ListedEnvironment,
        watch: &impl ScriptWatch,
    ) -> Result<Self, CopyError> {
        let outcome = copy.run_script(commands, environment.variables(), watch)?;
        let is_stopped_by_the_human = watch.stop_is_requested() && !outcome.timed_out();
        let hint = if outcome.succeeded() || is_stopped_by_the_human {
            None
        } else {
            environment.hint_after_a_failure(outcome.last_command_and_its_output())
        };
        Ok(Self {
            exit_code: outcome.exit_code(),
            timed_out: outcome.timed_out(),
            output: output_with_a_hint(outcome.output(), hint.as_deref()),
        })
    }

    pub fn with_a_last_line(self, line: &str) -> Self {
        Self {
            output: output_with_a_hint(&self.output, Some(line)),
            ..self
        }
    }

    pub fn that_could_not_run(failure: String) -> Self {
        Self {
            exit_code: None,
            timed_out: false,
            output: failure,
        }
    }
}
