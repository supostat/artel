use artel_core::readiness::GateRun;
use artel_proto::{
    CheckStage, CopiesPoint, CopyProblem, IsolationPoint, MeasuredCommand, PointState,
    ReasonNotChecked, RepeatabilityPoint, RunLimits, RunPoints, TimingPoint,
};

#[derive(Default)]
pub struct RunResults {
    pub has_a_gate: bool,
    pub obstacle: Option<ReasonNotChecked>,
    pub commands: Vec<MeasuredCommand>,
    pub gate_of_the_first_copy: Vec<GateRun>,
    pub gate_of_the_second_copy: Vec<GateRun>,
    pub copy_problems: Vec<CopyProblem>,
    pub setup_that_passes_only_alone: Option<String>,
    pub files_only_from_the_draft: Vec<String>,
    pub setup_only_from_the_draft: Vec<String>,
}

impl RunResults {
    pub fn into_points(self, limits: RunLimits, isolation: IsolationPoint) -> RunPoints {
        RunPoints {
            copies: CopiesPoint {
                state: self.state_of_the_copies(),
                problems: self.copy_problems.clone(),
                files_only_from_the_draft: self.files_only_from_the_draft.clone(),
                setup_only_from_the_draft: self.setup_only_from_the_draft.clone(),
            },
            repeatability: self.repeatability(),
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

    fn repeatability(&self) -> RepeatabilityPoint {
        let red_commands =
            GateRun::red_commands_of(&self.gate_of_the_first_copy, &self.gate_of_the_second_copy);
        let state = if !self.has_a_gate {
            ok_unless(Some(ReasonNotChecked::NoCommands))
        } else if red_commands.is_empty() {
            ok_unless(self.obstacle)
        } else {
            PointState::Problem
        };
        RepeatabilityPoint {
            state,
            red_commands,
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
