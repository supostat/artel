mod bun_test;
mod cargo_test;
mod jest;
mod nextest;
mod rspec;
mod vitest;

use std::collections::BTreeSet;

use super::text_without_terminal_codes::text_without_terminal_codes;

pub fn failed_tests_in(output: &str) -> BTreeSet<String> {
    let output = text_without_terminal_codes(output);
    [
        cargo_test::failed_tests_in,
        nextest::failed_tests_in,
        vitest::failed_tests_in,
        jest::failed_tests_in,
        bun_test::failed_tests_in,
        rspec::failed_tests_in,
    ]
    .into_iter()
    .flat_map(|failed_tests_of_a_tool| failed_tests_of_a_tool(&output))
    .collect()
}
