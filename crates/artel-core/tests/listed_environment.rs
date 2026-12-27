mod loaded_settings;

use std::collections::BTreeMap;
use std::ffi::OsString;

use artel_core::environment::{ListedEnvironment, VARIABLES_PASSED_ALWAYS};
use loaded_settings::loaded;

const EVERY_VARIABLE_PASSED_ALWAYS: &[(&str, &str)] = &[
    ("PATH", "/usr/bin:/bin"),
    ("HOME", "/home/dev"),
    ("USER", "dev"),
    ("LOGNAME", "dev"),
    ("SHELL", "/bin/zsh"),
    ("TMPDIR", "/tmp/dev"),
    ("LANG", "ru_RU.UTF-8"),
    ("LC_ALL", "C"),
    ("LC_CTYPE", "UTF-8"),
    ("TZ", "Europe/London"),
];

fn variables(named: &[(&str, &str)]) -> BTreeMap<String, OsString> {
    named
        .iter()
        .map(|&(name, value)| (name.to_owned(), OsString::from(value)))
        .collect()
}

fn passed_to_commands(
    project_config: &str,
    of_the_daemon: &[(&str, &str)],
) -> BTreeMap<String, OsString> {
    let of_the_daemon = variables(of_the_daemon);
    ListedEnvironment::of_commands(loaded(project_config).environment_variables(), |name| {
        of_the_daemon.get(name).cloned()
    })
    .variables()
    .clone()
}

#[test]
fn variables_passed_always_keep_the_values_of_the_daemon() {
    let of_the_daemon = [EVERY_VARIABLE_PASSED_ALWAYS, &[("DATABASE_URL", "db")]].concat();

    let passed = passed_to_commands("", &of_the_daemon);

    assert_eq!(passed, variables(EVERY_VARIABLE_PASSED_ALWAYS));
    assert_eq!(passed.len(), VARIABLES_PASSED_ALWAYS.len());
}

#[test]
fn variable_passed_always_that_the_daemon_lacks_does_not_appear() {
    let of_the_daemon = [("PATH", "/bin"), ("LANG", "C")];

    let passed = passed_to_commands("", &of_the_daemon);

    assert_eq!(passed, variables(&of_the_daemon));
}

#[test]
fn list_of_the_project_adds_to_the_variables_passed_always() {
    let passed = passed_to_commands(
        "[safety]\nenv = [\"DATABASE_URL\", \"PATH\"]",
        &[
            ("PATH", "/bin"),
            ("HOME", "/home/dev"),
            ("DATABASE_URL", "db"),
            ("AWS_SECRET_ACCESS_KEY", "key"),
        ],
    );

    assert_eq!(
        passed,
        variables(&[
            ("PATH", "/bin"),
            ("HOME", "/home/dev"),
            ("DATABASE_URL", "db"),
        ])
    );
}

#[test]
fn without_a_list_only_the_variables_passed_always_are_given() {
    for project_config in ["", "[safety]", "[safety]\nenv = []"] {
        let passed =
            passed_to_commands(project_config, &[("PATH", "/bin"), ("DATABASE_URL", "db")]);

        assert_eq!(passed, variables(&[("PATH", "/bin")]), "{project_config:?}");
    }
}

#[test]
fn listed_variable_is_passed_empty_when_it_is_empty_and_not_at_all_when_it_is_not_set() {
    let passed = passed_to_commands(
        "[safety]\nenv = [\"EMPTY_IN_THE_DAEMON\", \"NOT_SET_IN_THE_DAEMON\"]",
        &[("PATH", "/bin"), ("EMPTY_IN_THE_DAEMON", "")],
    );

    assert_eq!(
        passed,
        variables(&[("PATH", "/bin"), ("EMPTY_IN_THE_DAEMON", "")])
    );
}
