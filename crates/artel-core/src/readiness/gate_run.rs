use std::collections::BTreeSet;

use artel_proto::{
    CheckedCopy, FailedTest, MeasuredCommand, OutputTail, RedCommand, RedCommandVerdict,
};

use super::failed_tests::failed_tests_in;
use crate::environment::output_with_a_hint;
use crate::task::last_lines;
use crate::text_without_terminal_codes::text_without_terminal_codes;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateRun {
    command: String,
    is_green: bool,
    failed_tests: BTreeSet<String>,
    output_tail: String,
}

impl GateRun {
    pub fn new(
        measured: &MeasuredCommand,
        output: &str,
        hint: Option<&str>,
        output_tail_lines: u32,
    ) -> Self {
        let went_to_its_end = measured.exit_code.is_some();
        Self {
            command: measured.command.clone(),
            is_green: measured.is_green(),
            failed_tests: if went_to_its_end && !measured.is_green() {
                failed_tests_in(output)
            } else {
                BTreeSet::new()
            },
            output_tail: last_lines(
                &text_without_terminal_codes(&output_with_a_hint(output, hint)),
                output_tail_lines,
            ),
        }
    }

    pub fn red_commands_of(first_copy: &[Self], second_copy: &[Self]) -> Vec<RedCommand> {
        first_copy
            .iter()
            .zip(second_copy)
            .filter_map(|(first, second)| first.compared_with(second))
            .collect()
    }

    fn compared_with(&self, second: &Self) -> Option<RedCommand> {
        let has_unknown_tests =
            self.is_red_for_an_unknown_reason() || second.is_red_for_an_unknown_reason();
        let verdict = match (self.is_green, second.is_green) {
            (true, true) => return None,
            (false, true) => RedCommandVerdict::UnstableCommand {
                red_copy: CheckedCopy::First,
            },
            (true, false) => RedCommandVerdict::UnstableCommand {
                red_copy: CheckedCopy::Second,
            },
            (false, false) if !has_unknown_tests && self.failed_tests != second.failed_tests => {
                RedCommandVerdict::UnstableTests
            }
            (false, false) => RedCommandVerdict::AlwaysRed,
        };
        Some(RedCommand {
            command: self.command.clone(),
            verdict,
            failed_tests: self.failed_tests_of_both(second),
            output_tails: if has_unknown_tests {
                vec![
                    self.output_tail_of(CheckedCopy::First),
                    second.output_tail_of(CheckedCopy::Second),
                ]
            } else {
                Vec::new()
            },
        })
    }

    fn is_red_for_an_unknown_reason(&self) -> bool {
        !self.is_green && self.failed_tests.is_empty()
    }

    fn failed_tests_of_both(&self, second: &Self) -> Vec<FailedTest> {
        self.failed_tests
            .union(&second.failed_tests)
            .map(|name| FailedTest {
                name: name.clone(),
                copies: [(CheckedCopy::First, self), (CheckedCopy::Second, second)]
                    .into_iter()
                    .filter(|(_, run)| run.failed_tests.contains(name))
                    .map(|(copy, _)| copy)
                    .collect(),
            })
            .collect()
    }

    fn output_tail_of(&self, copy: CheckedCopy) -> OutputTail {
        OutputTail {
            copy,
            text: self.output_tail.clone(),
        }
    }
}
