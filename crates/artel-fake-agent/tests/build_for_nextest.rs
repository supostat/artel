use std::fs;
use std::process::Command;

use artel_fake_agent::variable_with_the_path_of;

fn build_for_nextest() -> Command {
    Command::new(env!("CARGO_BIN_EXE_build_for_nextest"))
}

#[test]
fn binaries_built_before_the_tests_are_handed_to_them_without_another_build() {
    let directory = tempfile::tempdir().expect("directory of the variables");
    let variables = directory.path().join("variables");
    fs::write(&variables, "EARLIER=kept\n").expect("file of the variables");

    let status = build_for_nextest()
        .env("NEXTEST_ENV", &variables)
        .env(
            variable_with_the_path_of("artel-fake-agent"),
            "/built/agent",
        )
        .env(variable_with_the_path_of("arteld"), "/built/daemon")
        .status()
        .expect("run of the program");

    assert!(status.success(), "{status}");
    assert_eq!(
        fs::read_to_string(&variables).expect("written variables"),
        "EARLIER=kept\n\
         BUILT_ARTEL_FAKE_AGENT=/built/agent\n\
         BUILT_ARTELD=/built/daemon\n"
    );
}

#[test]
fn program_run_without_nextest_is_refused_with_the_reason() {
    let output = build_for_nextest()
        .env_remove("NEXTEST_ENV")
        .output()
        .expect("run of the program");

    let refusal = String::from_utf8(output.stderr).expect("text of the refusal");
    assert!(!output.status.success());
    assert!(
        refusal.contains("only cargo nextest runs this program"),
        "{refusal}"
    );
}
