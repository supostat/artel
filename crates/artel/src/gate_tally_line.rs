use artel_proto::ListedGateTally;

pub fn gate_tally_line(tally: &ListedGateTally) -> String {
    format!(
        "{}\trole {}\tvisits {}\tpassed on the first attempt {}\tattempts {}\tturns {}\tceiling stops {}",
        tally.agent,
        tally.role,
        tally.visits,
        tally.passed_first_attempt,
        tally.attempts,
        tally.turns,
        tally.ceiling_stops
    )
}
