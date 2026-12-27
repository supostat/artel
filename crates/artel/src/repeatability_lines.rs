use artel_proto::{
    CheckedCopy, FailedTest, OutputTail, PointState, RedCommand, RedCommandVerdict,
    RepeatabilityPoint,
};

use crate::check_progress_line::copy_text;
use crate::point_line::point_line;

const BOTH_COPIES: &str = "both copies";
const NO_DIFFERENCE: &str =
    "\tremark\ttwo runs of the gate showed no difference, a rare one may stay unseen";
const RUNS_MAY_STOP_EARLY: &str = "\tremark\ta run that stops at a failed test does not reach the rest, so a test named for one copy may fail every time";

pub fn repeatability_lines(point: &RepeatabilityPoint) -> Vec<String> {
    let mut lines = vec![point_line("repeatability", point.state)];
    if point.state == PointState::Ok {
        lines.push(NO_DIFFERENCE.to_owned());
    }
    lines.extend(point.red_commands.iter().flat_map(red_command_lines));
    lines
}

fn red_command_lines(red_command: &RedCommand) -> Vec<String> {
    let mut lines = vec![format!(
        "\tproblem\t`{}` {}",
        red_command.command,
        verdict_text(red_command.verdict)
    )];
    lines.extend(red_command.failed_tests.iter().map(failed_test_line));
    if red_command.verdict == RedCommandVerdict::UnstableTests {
        lines.push(RUNS_MAY_STOP_EARLY.to_owned());
    }
    lines.extend(output_lines(&red_command.output_tails));
    lines
}

fn verdict_text(verdict: RedCommandVerdict) -> &'static str {
    match verdict {
        RedCommandVerdict::UnstableCommand {
            red_copy: CheckedCopy::First,
        } => "is unstable: red in the first copy, green in the second copy",
        RedCommandVerdict::UnstableCommand {
            red_copy: CheckedCopy::Second,
        } => "is unstable: green in the first copy, red in the second copy",
        RedCommandVerdict::UnstableTests => "is red in both copies, but not with the same tests",
        RedCommandVerdict::AlwaysRed => "is red in both copies",
    }
}

fn failed_test_line(failed_test: &FailedTest) -> String {
    let copies = match failed_test.copies.as_slice() {
        [copy] => copy_text(*copy),
        _ => BOTH_COPIES,
    };
    format!("\tfailed test\t{copies}\t{}", failed_test.name)
}

fn output_lines(output_tails: &[OutputTail]) -> Vec<String> {
    match output_tails {
        [first, second] if first.text == second.text => tail_lines(BOTH_COPIES, &first.text),
        _ => output_tails
            .iter()
            .flat_map(|tail| tail_lines(copy_text(tail.copy), &tail.text))
            .collect(),
    }
}

fn tail_lines(copies: &str, text: &str) -> Vec<String> {
    if text.is_empty() {
        return vec![format!("\tno output\t{copies}")];
    }
    let mut lines = vec![format!("\tend of the output\t{copies}")];
    lines.extend(text.lines().map(|line| format!("\t\t{line}")));
    lines
}
