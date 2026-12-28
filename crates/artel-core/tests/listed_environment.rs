mod loaded_settings;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::Path;

use artel_core::environment::{ListedEnvironment, VARIABLES_PASSED_ALWAYS, output_with_a_hint};
use artel_core::settings::{AcpAgent, AgentDescription, SharedSettings};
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

const VALUE_THAT_MUST_NOT_BE_SHOWN: &str = "correct-horse-battery-staple";

fn variables(named: &[(&str, &str)]) -> BTreeMap<String, OsString> {
    named
        .iter()
        .map(|&(name, value)| (name.to_owned(), OsString::from(value)))
        .collect()
}

fn environment_of_the_daemon(variables: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    variables
        .iter()
        .map(|&(name, value)| (OsString::from(name), OsString::from(value)))
        .collect()
}

fn environment_of_commands(
    project_config: &str,
    of_the_daemon: &[(&str, &str)],
) -> ListedEnvironment {
    ListedEnvironment::of_commands(
        loaded(project_config).environment_variables(),
        environment_of_the_daemon(of_the_daemon),
    )
}

fn passed_to_commands(
    project_config: &str,
    of_the_daemon: &[(&str, &str)],
) -> BTreeMap<String, OsString> {
    environment_of_commands(project_config, of_the_daemon)
        .variables()
        .clone()
}

fn hint_after(command_and_its_output: &str) -> Option<String> {
    environment_of_commands(
        "",
        &[
            ("PATH", "/bin"),
            ("DATABASE_URL", VALUE_THAT_MUST_NOT_BE_SHOWN),
            ("QUEUE_URL", VALUE_THAT_MUST_NOT_BE_SHOWN),
        ],
    )
    .hint_after_a_failure(command_and_its_output)
}

fn hint_about_variables_not_passed(names: &str) -> String {
    format!(
        "artel: the command or its output mentions {names}: set in arteld but not passed. \
         If the command needs such a variable, \
         name it in `env` of [safety] in config.toml of the project.\n"
    )
}

fn hint_about_variables_not_set(names: &str) -> String {
    format!(
        "artel: named in `env` of [safety] but not set in arteld: {names}. \
         arteld sees a new value only after its restart.\n"
    )
}

fn agent_naming(environment_variables: &[&str]) -> AcpAgent {
    let temporary_directory = tempfile::tempdir().unwrap();
    fs::write(
        temporary_directory.path().join("config.toml"),
        format!(
            "[agents.claude]\nkind = \"acp\"\ncommand = [\"claude-acp\"]\nenv = {environment_variables:?}\n"
        ),
    )
    .unwrap();
    let settings =
        SharedSettings::load(temporary_directory.path(), temporary_directory.path()).unwrap();
    match settings.agent("claude") {
        Some(AgentDescription::Acp(agent)) => agent.clone(),
        another => panic!("claude is not an ACP agent: {another:?}"),
    }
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

#[test]
fn agent_gets_its_own_list_beside_the_list_of_the_project_and_commands_do_not() {
    let project_config = "[safety]\nenv = [\"DATABASE_URL\"]";
    let of_the_daemon = [
        ("PATH", "/bin"),
        ("ANTHROPIC_API_KEY", "key of the agent"),
        ("DATABASE_URL", "db"),
        ("AWS_SECRET_ACCESS_KEY", "key"),
    ];

    let passed_to_the_agent = ListedEnvironment::of_agent(
        &agent_naming(&["ANTHROPIC_API_KEY", "NOT_SET_IN_THE_DAEMON"]),
        loaded(project_config).environment_variables(),
        environment_of_the_daemon(&of_the_daemon),
    );

    assert_eq!(
        passed_to_the_agent.variables(),
        &variables(&[
            ("PATH", "/bin"),
            ("ANTHROPIC_API_KEY", "key of the agent"),
            ("DATABASE_URL", "db"),
        ])
    );
    assert_eq!(
        passed_to_commands(project_config, &of_the_daemon),
        variables(&[("PATH", "/bin"), ("DATABASE_URL", "db")])
    );
}

#[test]
fn variable_of_the_daemon_is_hinted_at_when_the_command_or_its_output_names_it() {
    let hint = hint_about_variables_not_passed("DATABASE_URL");

    for command_and_its_output in [
        "make test\nKeyError: 'DATABASE_URL'\n",
        "psql \"$DATABASE_URL\"\nconnection refused\n",
        "make test\n\u{1b}[31mDATABASE_URL\u{1b}[0m is not set\n",
        "DATABASE_URL",
        "make test\nMY_DATABASE_URL and DATABASE_URL\n",
    ] {
        assert_eq!(
            hint_after(command_and_its_output).as_ref(),
            Some(&hint),
            "{command_and_its_output}"
        );
    }
}

#[test]
fn part_of_another_word_or_another_case_is_not_the_name_of_a_variable() {
    for command_and_its_output in [
        "make test\nno such table\n",
        "make test\nMY_DATABASE_URL is not set\n",
        "make test\nDATABASE_URLS is not set\n",
        "make test\nDATABASE_URL2 is not set\n",
        "make test\ndatabase_url is not set\n",
    ] {
        assert_eq!(
            hint_after(command_and_its_output),
            None,
            "{command_and_its_output}"
        );
    }
}

#[test]
fn one_line_names_every_mentioned_variable_and_no_value() {
    let hint = hint_after("make test\nQUEUE_URL or DATABASE_URL is not set\n").unwrap();

    assert_eq!(
        hint,
        hint_about_variables_not_passed("DATABASE_URL, QUEUE_URL")
    );
    assert!(!hint.contains(VALUE_THAT_MUST_NOT_BE_SHOWN));
}

#[test]
fn listed_variable_that_the_daemon_lacks_is_hinted_at_after_every_failure() {
    let environment = environment_of_commands(
        "[safety]\nenv = [\"QUEUE_URL\", \"CACHE_URL\", \"EMPTY\", \"QUEUE_URL\"]",
        &[("PATH", "/bin"), ("EMPTY", ""), ("DATABASE_URL", "db")],
    );

    assert_eq!(environment.named_but_not_set(), ["QUEUE_URL", "CACHE_URL"]);
    assert_eq!(
        environment.hint_after_a_failure("make test\nno such table\n"),
        Some(hint_about_variables_not_set("QUEUE_URL, CACHE_URL"))
    );
    assert_eq!(
        environment.hint_after_a_failure("make test\nDATABASE_URL is not set\n"),
        Some(format!(
            "{}{}",
            hint_about_variables_not_passed("DATABASE_URL"),
            hint_about_variables_not_set("QUEUE_URL, CACHE_URL")
        ))
    );
}

#[test]
fn proxies_certificates_and_the_ssh_agent_may_be_needed_until_the_project_names_them() {
    let of_the_daemon = [
        ("PATH", "/bin"),
        ("DATABASE_URL", "db"),
        ("HTTPS_PROXY", "proxy"),
        ("https_proxy", "proxy"),
        ("NODE_EXTRA_CA_CERTS", "/certificates"),
        ("SSH_AUTH_SOCK", "/socket"),
    ];

    let without_a_list = environment_of_commands("", &of_the_daemon);
    let with_a_list = environment_of_commands(
        "[safety]\nenv = [\"HTTPS_PROXY\", \"https_proxy\", \"NO_PROXY\"]",
        &of_the_daemon,
    );

    assert_eq!(
        without_a_list.may_be_needed().collect::<Vec<_>>(),
        [
            "HTTPS_PROXY",
            "NODE_EXTRA_CA_CERTS",
            "SSH_AUTH_SOCK",
            "https_proxy"
        ]
    );
    assert_eq!(
        with_a_list.may_be_needed().collect::<Vec<_>>(),
        ["NODE_EXTRA_CA_CERTS", "SSH_AUTH_SOCK"]
    );
}

#[test]
fn variables_of_the_shell_and_of_the_harness_are_never_hinted_at() {
    let names = [
        "PWD",
        "OLDPWD",
        "SHLVL",
        "_",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_KEY_0",
        "ARTEL_AGENT",
        "ARTEL_STACK_STATE",
    ];
    let environment = environment_of_commands("", &names.map(|name| (name, "set")));

    assert!(environment.not_passed().is_empty());
    assert_eq!(environment.hint_after_a_failure(&names.join(" ")), None);
}

#[test]
fn folder_of_the_stack_state_reaches_only_the_commands_that_are_given_it() {
    let of_the_daemon = [("PATH", "/bin"), ("ARTEL_STACK_STATE", "/of/the/daemon")];

    let of_a_gate = environment_of_commands("", &of_the_daemon);
    let of_a_snapshot = environment_of_commands("", &of_the_daemon)
        .with_the_stack_state_in(Path::new("/states/demo-7-42"));

    assert_eq!(of_a_gate.variables(), &variables(&[("PATH", "/bin")]));
    assert_eq!(
        of_a_snapshot.variables(),
        &variables(&[("PATH", "/bin"), ("ARTEL_STACK_STATE", "/states/demo-7-42")])
    );
}

#[test]
fn hint_begins_on_its_own_line_and_output_without_a_hint_stays_as_it_was() {
    let hint = Some("artel: a hint\n");

    for (output, output_and_hint) in [
        ("cut short", "cut short\nartel: a hint\n"),
        ("whole\n", "whole\nartel: a hint\n"),
        ("", "artel: a hint\n"),
    ] {
        assert_eq!(output_with_a_hint(output, hint), output_and_hint);
        assert_eq!(output_with_a_hint(output, None), output);
    }
}
