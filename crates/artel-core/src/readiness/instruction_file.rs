pub const INSTRUCTION_FILES: [&str; 4] =
    ["CLAUDE.md", ".claude/CLAUDE.md", "AGENTS.md", "GEMINI.md"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstructionFile {
    pub path: String,
    pub text: String,
    pub is_in_git: bool,
}
