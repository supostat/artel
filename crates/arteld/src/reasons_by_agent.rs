use artel_agents::AgentRejection;

const SHOWN_LINES_THE_AGENT_PRINTED: usize = 5;

pub fn reasons_by_agent(rejections: &[AgentRejection]) -> String {
    rejections.iter().map(reason_of).collect()
}

fn reason_of(rejection: &AgentRejection) -> String {
    let mut reason = format!("{}: {}\n", rejection.agent, rejection.reason);
    let printed_lines: Vec<&str> = rejection.printed.lines().collect();
    if printed_lines.is_empty() {
        return reason;
    }
    let first_shown = printed_lines
        .len()
        .saturating_sub(SHOWN_LINES_THE_AGENT_PRINTED);
    reason.push_str("last lines the agent printed:\n");
    for line in &printed_lines[first_shown..] {
        reason.push_str(&format!("  {line}\n"));
    }
    reason
}
