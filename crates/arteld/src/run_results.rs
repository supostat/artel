use artel_proto::{
    CheckStage, CopiesPoint, CopyProblem, IsolationPoint, MeasuredCommand, PointState,
    ReasonNotChecked, RunLimits, RunPoints, TimingPoint,
};

pub struct RunResults {
    pub has_a_gate: bool,
    pub obstacle: Option<ReasonNotChecked>,
    pub commands: Vec<MeasuredCommand>,
    pub copy_problems: Vec<CopyProblem>,
}

impl RunResults {
    pub fn into_points(self, limits: RunLimits, isolation: IsolationPoint) -> RunPoints {
        RunPoints {
            copies: CopiesPoint {
                state: self.state_of_the_copies(),
                problems: self.copy_problems.clone(),
            },
            repeatability: self.state_of_the_repeatability(),
            timing: TimingPoint {
                state: self.state_of_the_timing(),
                limits: (!self.commands.is_empty()).then_some(limits),
                commands: self.commands,
            },
            isolation,
        }
    }

    fn state_of_the_copies(&self) -> PointState {
        if self.copy_problems.is_empty() {
            ok_unless(self.obstacle)
        } else {
            PointState::Problem
        }
    }

    fn state_of_the_timing(&self) -> PointState {
        if self.commands.iter().any(|command| command.timed_out) {
            PointState::Problem
        } else if !self.has_a_gate {
            ok_unless(Some(ReasonNotChecked::NoCommands))
        } else if self.commands_of_the_gate().next().is_none() {
            ok_unless(self.obstacle)
        } else {
            PointState::Ok
        }
    }

    fn state_of_the_repeatability(&self) -> PointState {
        if !self.has_a_gate {
            ok_unless(Some(ReasonNotChecked::NoCommands))
        } else if self.obstacle.is_some()
            || self.commands_of_the_gate().all(MeasuredCommand::is_green)
        {
            ok_unless(self.obstacle)
        } else {
            PointState::Problem
        }
    }

    fn commands_of_the_gate(&self) -> impl Iterator<Item = &MeasuredCommand> {
        self.commands
            .iter()
            .filter(|command| command.stage == CheckStage::Gate)
    }
}

fn ok_unless(obstacle: Option<ReasonNotChecked>) -> PointState {
    match obstacle {
        Some(reason) => PointState::NotChecked { reason },
        None => PointState::Ok,
    }
}
