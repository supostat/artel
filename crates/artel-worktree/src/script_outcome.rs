#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptOutcome {
    exit_code: Option<i32>,
    timed_out: bool,
    output: String,
}

impl ScriptOutcome {
    pub(crate) fn of_a_script_that_ended(exit_code: Option<i32>, output: String) -> Self {
        Self {
            exit_code,
            timed_out: false,
            output,
        }
    }

    pub(crate) fn of_a_stopped_script(timed_out: bool, output: String) -> Self {
        Self {
            exit_code: None,
            timed_out,
            output,
        }
    }

    pub fn succeeded(&self) -> bool {
        self.exit_code == Some(0)
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }

    pub fn timed_out(&self) -> bool {
        self.timed_out
    }

    pub fn output(&self) -> &str {
        &self.output
    }
}
