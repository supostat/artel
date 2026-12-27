use artel_proto::InstructionDifference;

use super::InstructionFile;
use super::tool_call::ToolCall;

const FENCES: [&str; 2] = ["```", "~~~"];

pub fn differences_from_the_checked_commands(
    instruction_files: &[InstructionFile],
    checked_commands: &[String],
) -> Vec<InstructionDifference> {
    let checked_calls: Vec<ToolCall> = checked_commands
        .iter()
        .flat_map(|command| ToolCall::all_in(command))
        .collect();
    let mut differences = Vec::new();
    for file in instruction_files {
        for call in code_in(&file.text).into_iter().flat_map(ToolCall::all_in) {
            let difference = InstructionDifference {
                file: file.path.clone(),
                command: call.to_string(),
            };
            if !checked_calls.contains(&call) && !differences.contains(&difference) {
                differences.push(difference);
            }
        }
    }
    differences
}

fn code_in(markdown: &str) -> Vec<&str> {
    let mut code = Vec::new();
    let mut open_fence = None;
    for line in markdown.lines() {
        let fence_of_the_line = FENCES
            .into_iter()
            .find(|fence| line.trim_start().starts_with(fence));
        match (open_fence, fence_of_the_line) {
            (None, Some(fence)) => open_fence = Some(fence),
            (Some(open), Some(fence)) if open == fence => open_fence = None,
            (Some(_), _) => code.push(line),
            (None, None) => code.extend(line.split('`').skip(1).step_by(2)),
        }
    }
    code
}
