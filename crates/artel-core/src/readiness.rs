mod agent_instructions;
mod committed_files;
mod config_draft;
mod env_file;
mod found_commands;
mod instruction_file;
mod justfile;
mod makefile;
mod node_project;
mod package_manager;
mod project_gates;
mod ruby_project;
mod rust_project;
mod secret_files;
mod stack_name;
mod tool_call;

pub use agent_instructions::differences_from_the_checked_commands;
pub use committed_files::CommittedFiles;
pub use config_draft::ConfigDraft;
pub use found_commands::FoundCommands;
pub use instruction_file::{INSTRUCTION_FILES, InstructionFile};
pub use project_gates::ProjectGates;
pub use secret_files::secrets_among;
pub use stack_name::{
    StackNameSources, VARIABLE_WITH_THE_STACK_NAME, copies_would_share_the_stack,
};
