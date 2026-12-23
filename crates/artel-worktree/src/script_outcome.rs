#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptOutcome {
    exit_code: Option<i32>,
    output: String,
}

impl ScriptOutcome {
    pub(crate) fn new(exit_code: Option<i32>, output: String) -> Self {
        Self { exit_code, output }
    }

    pub fn succeeded(&self) -> bool {
        self.exit_code == Some(0)
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }

    pub fn output(&self) -> &str {
        &self.output
    }
}
