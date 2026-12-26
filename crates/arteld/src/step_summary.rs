use std::fmt::{self, Display, Formatter};

pub struct StepSummary {
    pub step: String,
    pub summary: Option<String>,
}

impl Display for StepSummary {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match &self.summary {
            Some(summary) => write!(formatter, "`{}`: {}", self.step, summary.trim()),
            None => write!(formatter, "`{}`", self.step),
        }
    }
}
