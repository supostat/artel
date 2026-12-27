use artel_core::readiness::{GateRun, failed_tests_in};
use artel_proto::{
    CheckStage, CheckedCopy, FailedTest, MeasuredCommand, OutputTail, RedCommand, RedCommandVerdict,
};

const FIRST: CheckedCopy = CheckedCopy::First;
const SECOND: CheckedCopy = CheckedCopy::Second;

const CARGO_TEST: &str = include_str!("output_of_test_tools/cargo_test_1_94.txt");
const NEXTEST: &str = include_str!("output_of_test_tools/nextest_0_9_154.txt");
const NEXTEST_WITH_RETRIES: &str =
    include_str!("output_of_test_tools/nextest_0_9_154_with_retries.txt");
const VITEST: &str = include_str!("output_of_test_tools/vitest_5_1.txt");
const VITEST_IN_COLOR: &str = include_str!("output_of_test_tools/vitest_5_1_in_color.txt");
const JEST: &str = include_str!("output_of_test_tools/jest_30_5.txt");
const JEST_IN_COLOR: &str = include_str!("output_of_test_tools/jest_30_5_in_color.txt");
const BUN_TEST: &str = include_str!("output_of_test_tools/bun_1_4.txt");
const BUN_TEST_IN_COLOR: &str = include_str!("output_of_test_tools/bun_1_4_in_color.txt");
const RSPEC: &str = include_str!("output_of_test_tools/rspec_3_13.txt");
const RSPEC_IN_COLOR: &str = include_str!("output_of_test_tools/rspec_3_13_in_color.txt");
const RSPEC_WITH_AN_UNLOADED_FILE: &str =
    include_str!("output_of_test_tools/rspec_3_13_with_an_unloaded_file.txt");

const FINAL_STATUSES_IN_THE_SNAPSHOT_OF_NEXTEST: &str = "\
     Summary [   2.012s] 20 tests run: 8 passed, 12 failed, 0 skipped
        PASS [   1.000s] ( 20/100) my-binary-id pass
        LEAK [   2.000s] ( 21/100) my-binary-id leak_pass
TIMEOUT-PASS [ 240.000s] ( 22/100) my-binary-id timeout_pass
        SLOW [  30.000s] ( 23/100) my-binary-id pass_slow
 SLOW + LEAK [  30.000s] ( 24/100) my-binary-id leak_pass_slow
 SLOW+TMPASS [ 300.000s] ( 25/100) my-binary-id timeout_pass_slow
   FLAKY 2/2 [   1.000s] ( 26/100) my-binary-id flaky
 FLKY-FL 2/2 [   1.000s] ( 27/100) my-binary-id flaky_fail
        FAIL [   1.000s] ( 28/100) my-binary-id fail
 FAIL + LEAK [   1.000s] ( 29/100) my-binary-id fail_leak
       XFAIL [   1.000s] ( 30/100) my-binary-id exec_fail
   LEAK-FAIL [   1.000s] ( 31/100) my-binary-id leak_fail
     TIMEOUT [  60.000s] ( 32/100) my-binary-id timeout_fail
     SIGSEGV [   1.000s] ( 33/100) my-binary-id abort_unix
       ABORT [   1.000s] ( 34/100) my-binary-id abort_windows
           - with code 0xc0000005: Access violation
  TRY 2 FAIL [   1.000s] ( 35/100) my-binary-id fail_retry
 TRY 2 FL+LK [   1.000s] ( 36/100) my-binary-id fail_leak_retry
TRY 2 LKFAIL [   1.000s] ( 37/100) my-binary-id leak_fail_retry
   TRY 2 TMT [  60.000s] ( 38/100) my-binary-id timeout_fail_retry
";

fn names(output: &str) -> Vec<String> {
    failed_tests_in(output).into_iter().collect()
}

fn gate_run(exit_code: Option<i32>, output: &str) -> GateRun {
    gate_run_with_a_hint(exit_code, output, None)
}

fn gate_run_with_a_hint(exit_code: Option<i32>, output: &str, hint: Option<&str>) -> GateRun {
    GateRun::new(
        &MeasuredCommand {
            copy: FIRST,
            stage: CheckStage::Gate,
            command: "make test".to_owned(),
            exit_code,
            timed_out: exit_code.is_none(),
            tests: None,
            duration_milliseconds: 700,
        },
        output,
        hint,
        2,
    )
}

fn compared(first: GateRun, second: GateRun) -> Option<RedCommand> {
    GateRun::red_commands_of(&[first], &[second]).pop()
}

fn failed_test(name: &str, copies: &[CheckedCopy]) -> FailedTest {
    FailedTest {
        name: name.to_owned(),
        copies: copies.to_vec(),
    }
}

fn output_tail(copy: CheckedCopy, text: &str) -> OutputTail {
    OutputTail {
        copy,
        text: text.to_owned(),
    }
}

#[test]
fn tests_failed_in_a_run_of_cargo_test_1_94_are_named_with_their_package_and_target() {
    assert_eq!(
        names(CARGO_TEST),
        [
            "-p shop --doc shop/src/lib.rs - (line 1)",
            "-p shop --lib tests::adds_wrong",
            "-p shop --lib tests::refuses",
            "-p shop --test cart adds_wrong",
            "-p till --test cart adds_wrong",
        ]
    );
}

#[test]
fn tests_failed_in_a_run_of_cargo_test_1_94_without_its_errors_keep_their_own_names() {
    let standard_output: String = CARGO_TEST
        .lines()
        .filter(|line| !line.starts_with("error: "))
        .map(|line| format!("{line}\n"))
        .collect();

    assert_eq!(
        names(&standard_output),
        [
            "adds_wrong",
            "shop/src/lib.rs - (line 1)",
            "tests::adds_wrong",
            "tests::refuses",
        ]
    );
}

#[test]
fn tests_failed_in_a_run_of_nextest_0_9_154_are_named_with_their_binary() {
    assert_eq!(
        names(NEXTEST),
        [
            "shop tests::adds_wrong",
            "shop tests::refuses",
            "shop::cart adds_wrong",
            "till::cart adds_wrong",
        ]
    );
}

#[test]
fn a_retried_test_of_nextest_0_9_154_is_named_only_when_its_last_try_failed() {
    assert_eq!(
        names(NEXTEST_WITH_RETRIES),
        [
            "shop tests::adds_wrong",
            "shop tests::refuses",
            "shop::cart aborts",
            "shop::cart adds_wrong",
            "shop::cart is_empty",
            "till::cart adds_wrong",
            "till::cart hangs",
        ]
    );
}

#[test]
fn tries_of_a_second_run_of_nextest_0_9_154_in_the_same_output_are_not_named_either() {
    let two_runs = format!("{NEXTEST}{NEXTEST_WITH_RETRIES}");

    assert_eq!(names(&two_runs), names(NEXTEST_WITH_RETRIES));
}

#[test]
fn every_failed_status_in_the_snapshot_of_the_nextest_repository_is_known() {
    assert_eq!(
        names(FINAL_STATUSES_IN_THE_SNAPSHOT_OF_NEXTEST),
        [
            "my-binary-id abort_unix",
            "my-binary-id abort_windows",
            "my-binary-id exec_fail",
            "my-binary-id fail",
            "my-binary-id fail_leak",
            "my-binary-id fail_leak_retry",
            "my-binary-id fail_retry",
            "my-binary-id flaky_fail",
            "my-binary-id leak_fail",
            "my-binary-id leak_fail_retry",
            "my-binary-id timeout_fail",
            "my-binary-id timeout_fail_retry",
        ]
    );
}

#[test]
fn tests_failed_in_a_run_of_vitest_5_1_are_named_without_the_list_of_their_tries() {
    assert_eq!(
        names(VITEST),
        [
            "vitest/broken.test.js",
            "vitest/cart.test.js > cart > adds an item",
            "vitest/cart.test.js > cart > is tried again",
        ]
    );
    assert_eq!(
        names(VITEST_IN_COLOR),
        [
            "vitest/broken.test.js",
            "vitest/cart.test.js > cart > adds an item",
            "vitest/cart.test.js > cart > is tried again",
            "vitest/cart.test.js > cart > when empty > has no total",
            "vitest/price.test.js > price > zero",
        ]
    );
}

#[test]
fn brackets_at_the_end_of_a_vitest_name_that_name_no_try_stay() {
    assert_eq!(
        names(" FAIL  cart.test.js > adds (twice)\n FAIL  cart.test.js > sums (2, 3)\n"),
        ["cart.test.js > adds (twice)", "cart.test.js > sums (2, 3)"]
    );
}

#[test]
fn tests_failed_in_a_run_of_jest_30_5_are_named_with_their_file_and_without_its_duration() {
    assert_eq!(
        names(JEST),
        [
            "jest/broken.test.js",
            "jest/cart.test.js › cart › adds an item",
        ]
    );
    assert!(JEST_IN_COLOR.contains("5.5"));
    assert_eq!(
        names(JEST_IN_COLOR),
        [
            "jest/broken.test.js",
            "jest/cart.test.js › cart › adds an item",
            "jest/cart.test.js › cart › when empty › has no total",
        ]
    );
}

#[test]
fn tests_failed_in_a_run_of_bun_1_4_are_named_with_their_file_and_without_duration_and_attempt() {
    for output in [BUN_TEST, BUN_TEST_IN_COLOR] {
        assert_eq!(
            names(output),
            [
                "cart.test.ts > a cart > is paid at the second try",
                "cart.test.ts > a cart > with goods > counts > sums them [twice]",
                "cart.test.ts > a cart > with goods > has price 2",
                "cart.test.ts > adds goods",
                "cart.test.ts > waits for the warehouse",
                "packages/web/page.test.ts > a page > (unnamed)",
                "packages/web/page.test.ts > adds goods",
                "packages/web/unloaded.test.ts",
            ]
        );
    }
}

#[test]
fn dots_and_groups_of_a_ci_do_not_hide_the_file_of_a_test_of_bun() {
    assert_eq!(
        names("bun test v1.4.0 (34cbb9a40)\n..\ncart.test.ts:\n.\n(fail) adds goods\n"),
        ["cart.test.ts > adds goods"]
    );
    assert_eq!(
        names("bun test v1.4.0 (34cbb9a40)\n\n::group::cart.test.ts:\n(fail) adds goods\n"),
        ["cart.test.ts > adds goods"]
    );
}

#[test]
fn brackets_at_the_end_of_a_name_of_bun_that_are_no_duration_and_no_attempt_stay() {
    assert_eq!(
        names("bun test v1.4.0\ncart.test.ts:\n(fail) adds [2 items]\n(fail) sums (attempt one)\n"),
        [
            "cart.test.ts > adds [2 items]",
            "cart.test.ts > sums (attempt one)"
        ]
    );
}

#[test]
fn examples_failed_in_a_run_of_rspec_3_13_are_named_with_their_place() {
    assert_eq!(
        names(RSPEC),
        [
            "'./spec/cart_spec.rb[1:5]' # Cart is never negative",
            "./spec/cart_spec.rb:2 # Cart adds an item",
        ]
    );
    assert_eq!(
        names(RSPEC_IN_COLOR),
        [
            "'./spec/cart_spec.rb[1:5]' # Cart is never negative",
            "./spec/cart_spec.rb:11 # Cart when empty has no total",
            "./spec/cart_spec.rb:2 # Cart adds an item",
        ]
    );
    assert_eq!(
        names(RSPEC_WITH_AN_UNLOADED_FILE),
        ["./spec/broken_spec.rb"]
    );
}

#[test]
fn output_of_another_tool_names_no_tests() {
    for output in [
        "",
        "make: *** [lint] Error 1\n",
        "failures:\n    not::a_test\n\nthe end\n",
        "Summary [ of the day ]\n  FAIL [soon] maybe\n",
        "PASS cart.test.js\n  ● printed by a test\n  ● and this is a list\n",
        "rspec ./spec/cart_spec.rb:2 # typed by a human\n",
        "cart.test.ts:\n(fail) adds goods [0.12ms]\n",
        "bun test v1.4.0 (34cbb9a40)\nResults:\n(fail) adds goods [0.12ms]\n",
    ] {
        assert_eq!(names(output), Vec::<String>::new(), "{output}");
    }
}

#[test]
fn two_green_runs_leave_nothing_to_report() {
    assert_eq!(
        compared(gate_run(Some(0), "one\n"), gate_run(Some(0), "two\n")),
        None
    );
}

#[test]
fn a_command_red_in_one_copy_only_is_unstable_and_its_failed_tests_are_named() {
    let red_in_the_second = compared(gate_run(Some(0), ""), gate_run(Some(1), JEST));
    let red_in_the_first = compared(gate_run(Some(1), JEST), gate_run(Some(0), ""));

    assert_eq!(
        red_in_the_second,
        Some(RedCommand {
            command: "make test".to_owned(),
            verdict: RedCommandVerdict::UnstableCommand { red_copy: SECOND },
            failed_tests: vec![
                failed_test("jest/broken.test.js", &[SECOND]),
                failed_test("jest/cart.test.js › cart › adds an item", &[SECOND]),
            ],
            output_tails: Vec::new(),
        })
    );
    assert_eq!(
        red_in_the_first.unwrap().verdict,
        RedCommandVerdict::UnstableCommand { red_copy: FIRST }
    );
}

#[test]
fn two_red_runs_with_different_tests_name_the_tests_that_failed_once() {
    let red_command = compared(
        gate_run(Some(1), VITEST),
        gate_run(Some(1), VITEST_IN_COLOR),
    )
    .unwrap();

    assert_eq!(red_command.verdict, RedCommandVerdict::UnstableTests);
    assert_eq!(
        red_command.failed_tests,
        [
            failed_test("vitest/broken.test.js", &[FIRST, SECOND]),
            failed_test(
                "vitest/cart.test.js > cart > adds an item",
                &[FIRST, SECOND]
            ),
            failed_test(
                "vitest/cart.test.js > cart > is tried again",
                &[FIRST, SECOND]
            ),
            failed_test(
                "vitest/cart.test.js > cart > when empty > has no total",
                &[SECOND]
            ),
            failed_test("vitest/price.test.js > price > zero", &[SECOND]),
        ]
    );
    assert_eq!(red_command.output_tails, []);
}

#[test]
fn two_red_runs_with_the_same_tests_are_one_red_command() {
    let red_command =
        compared(gate_run(Some(1), RSPEC), gate_run(Some(1), RSPEC)).expect("the gate is red");

    assert_eq!(red_command.verdict, RedCommandVerdict::AlwaysRed);
    assert!(
        red_command
            .failed_tests
            .iter()
            .all(|test| test.copies == [FIRST, SECOND])
    );
    assert_eq!(red_command.failed_tests.len(), 2);
    assert_eq!(red_command.output_tails, []);
}

#[test]
fn a_red_run_without_known_tests_shows_the_end_of_both_outputs_without_colors() {
    let first = gate_run(Some(2), "one\n\u{1b}[31mtwo\u{1b}[39m\nthree\n");
    let second = gate_run(Some(0), "four\n");

    assert_eq!(
        compared(first, second),
        Some(RedCommand {
            command: "make test".to_owned(),
            verdict: RedCommandVerdict::UnstableCommand { red_copy: FIRST },
            failed_tests: Vec::new(),
            output_tails: vec![
                output_tail(FIRST, "two\nthree"),
                output_tail(SECOND, "four")
            ],
        })
    );
}

#[test]
fn a_run_stopped_at_its_limit_is_not_compared_by_the_tests_it_had_time_to_name() {
    let red_command = compared(gate_run(None, RSPEC), gate_run(Some(1), RSPEC_IN_COLOR)).unwrap();

    assert_eq!(red_command.verdict, RedCommandVerdict::AlwaysRed);
    assert_eq!(
        red_command.output_tails[0],
        output_tail(
            FIRST,
            "rspec './spec/cart_spec.rb[1:5]' # Cart is never negative\n"
        )
    );
}

#[test]
fn a_hint_ends_the_shown_output_but_names_no_failed_test() {
    let hint =
        Some("failures:\n    named_only_by_the_hint\n\ntest result: FAILED. 0 passed; 1 failed;\n");
    let without_known_tests = compared(
        gate_run_with_a_hint(Some(2), "one\ntwo", Some("artel: a hint\n")),
        gate_run_with_a_hint(Some(2), "one\ntwo\n", Some("artel: a hint\n")),
    )
    .unwrap();
    let with_known_tests = compared(
        gate_run_with_a_hint(Some(1), RSPEC, hint),
        gate_run(Some(1), RSPEC),
    )
    .unwrap();

    assert_eq!(
        without_known_tests.output_tails,
        [
            output_tail(FIRST, "two\nartel: a hint"),
            output_tail(SECOND, "two\nartel: a hint"),
        ]
    );
    assert_eq!(with_known_tests.verdict, RedCommandVerdict::AlwaysRed);
    assert!(
        with_known_tests
            .failed_tests
            .iter()
            .all(|test| test.copies == [FIRST, SECOND]),
        "{:?}",
        with_known_tests.failed_tests
    );
}
