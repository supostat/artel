#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldPlace {
    TopLevel,
    RegisteredProject,
    Gate,
    Worktree,
    Decisions,
    Safety,
    Step,
}
