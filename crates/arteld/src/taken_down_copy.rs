use artel_proto::{CopyProblem, MeasuredCommand};

pub struct TakenDownCopy {
    pub commands: Vec<MeasuredCommand>,
    pub problems: Vec<CopyProblem>,
}
