use artel_proto::{PointState, ReasonNotChecked};

pub fn point_line(name: &str, state: PointState) -> String {
    match state {
        PointState::Ok => format!("{name}\tok"),
        PointState::Problem => format!("{name}\tproblem"),
        PointState::NotChecked { reason } => {
            format!("{name}\tnot checked\t{}", reason_text(reason))
        }
    }
}

fn reason_text(reason: ReasonNotChecked) -> &'static str {
    match reason {
        ReasonNotChecked::NoCommands => "there are no commands to run",
        ReasonNotChecked::StackNotDescribed => {
            "config.toml has no `setup`, so the stack of the project is not described"
        }
        ReasonNotChecked::NoWorkingCopies => "the check made no working copies",
        ReasonNotChecked::SetupFailed => "setup of a working copy failed",
        ReasonNotChecked::ReportWithoutThePoint => {
            "the report is older than this point, a new check fills it in"
        }
    }
}
