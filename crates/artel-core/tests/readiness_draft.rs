mod committed_repository;
mod loaded_settings;

use artel_core::readiness::{ConfigDraft, InstructionFile, RunsOfTheCheck, secrets_among};
use artel_core::settings::ProjectSettings;
use artel_proto::{
    CheckStage, CheckedCopy, MeasuredCommand, MentionedVariable, PointState, ReasonNotChecked,
    RunLimits, TimingPoint,
};
use committed_repository::{committed, found_in, instructions};
use loaded_settings::loaded;

const NODE_PROJECT_WITH_A_STACK: &[(&str, &str)] = &[
    (
        "package.json",
        r#"{ "scripts": { "test": "vitest run", "lint": "eslint ." } }"#,
    ),
    ("package-lock.json", "{}"),
    ("compose.yaml", "services: {}\n"),
];

const FIRST: CheckedCopy = CheckedCopy::First;
const SECOND: CheckedCopy = CheckedCopy::Second;
const SECOND_IN_MILLISECONDS: u64 = 1_000;
const MINUTE: u64 = 60 * SECOND_IN_MILLISECONDS;

const LIMITS: RunLimits = RunLimits {
    copy_script_milliseconds: 30 * MINUTE,
    gate_command_milliseconds: 15 * MINUTE,
};

fn measured(copy: CheckedCopy, stage: CheckStage, command: &str) -> MeasuredCommand {
    MeasuredCommand {
        copy,
        stage,
        command: command.to_owned(),
        exit_code: Some(0),
        timed_out: false,
        tests: None,
        duration_milliseconds: SECOND_IN_MILLISECONDS,
    }
}

fn lasted(milliseconds: u64, command: MeasuredCommand) -> MeasuredCommand {
    MeasuredCommand {
        duration_milliseconds: milliseconds,
        ..command
    }
}

fn failed(command: MeasuredCommand) -> MeasuredCommand {
    MeasuredCommand {
        exit_code: Some(1),
        ..command
    }
}

fn stopped_at_the_limit(command: MeasuredCommand) -> MeasuredCommand {
    MeasuredCommand {
        exit_code: None,
        timed_out: true,
        ..command
    }
}

fn green_runs_of_the_node_project() -> Vec<MeasuredCommand> {
    [FIRST, SECOND]
        .into_iter()
        .flat_map(|copy| {
            [
                measured(copy, CheckStage::Setup, "npm ci"),
                measured(copy, CheckStage::Gate, "npm run test"),
                measured(copy, CheckStage::Gate, "npm run lint"),
            ]
        })
        .collect()
}

fn draft_of(
    files: &[(&str, &str)],
    needed_files: &[&str],
    instruction_files: &[InstructionFile],
    config_of_the_human: Option<&str>,
) -> String {
    draft_after(
        Vec::new(),
        files,
        needed_files,
        instruction_files,
        config_of_the_human,
    )
}

fn draft_after(
    commands: Vec<MeasuredCommand>,
    files: &[(&str, &str)],
    needed_files: &[&str],
    instruction_files: &[InstructionFile],
    config_of_the_human: Option<&str>,
) -> String {
    let has_runs = !commands.is_empty();
    let timing = TimingPoint {
        state: if has_runs {
            PointState::Ok
        } else {
            PointState::NotChecked {
                reason: ReasonNotChecked::NoWorkingCopies,
            }
        },
        limits: has_runs.then_some(LIMITS),
        commands,
    };
    let needed_files: Vec<String> = needed_files.iter().map(|file| (*file).to_owned()).collect();
    ConfigDraft {
        files: &committed(files),
        found_commands: &found_in(files),
        needed_files: &needed_files,
        instruction_files,
        secrets: &secrets_among(needed_files.iter().map(String::as_str)),
        variables_not_passed: &[],
    }
    .text(
        config_of_the_human,
        &RunsOfTheCheck {
            timing: &timing,
            quick_check_limit_milliseconds: MINUTE,
            copies_got_the_files_of_the_draft: has_runs && config_of_the_human.is_none(),
        },
    )
    .unwrap()
}

fn with_accepted(draft: &str, beginnings_of_the_settings: &[&str]) -> String {
    draft
        .lines()
        .map(|line| {
            let setting = line.strip_prefix("# ").unwrap_or(line);
            let is_accepted = beginnings_of_the_settings
                .iter()
                .any(|beginning| setting.starts_with(beginning));
            if is_accepted { setting } else { line }
        })
        .map(|line| format!("{line}\n"))
        .collect()
}

fn texts(settings: &ProjectSettings, key: &str) -> Vec<String> {
    settings.worktree_section()[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap().to_owned())
        .collect()
}

fn without_added_lines(draft: &str, config: &str) -> String {
    let mut lines_of_the_human = config.lines().peekable();
    let mut kept = String::new();
    for line in draft.lines() {
        if lines_of_the_human.next_if_eq(&line).is_some() {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    kept
}

#[test]
fn draft_of_a_check_without_runs_turns_nothing_on_and_says_why() {
    let draft = draft_of(
        NODE_PROJECT_WITH_A_STACK,
        &[".env"],
        &[InstructionFile {
            is_in_git: false,
            ..instructions("CLAUDE.md", "Rules\n")
        }],
        None,
    );

    assert_eq!(
        draft,
        "\
# Draft of config.toml, made by `artel project check`.
# A setting stays a comment until the check has seen it work in a working copy.

[worktree]
# Proposed by `artel project check`:
# Not turned on, the check did not run `npm ci`:
# setup = [\"npm ci\"]
# Not turned on, the check did not copy these files:
# copy = [\".env\", \"CLAUDE.md\"]
# Not turned on, the check never starts a stack by itself:
# setup = [\"npm ci\", \"docker compose up -d\"]
# teardown = [\"docker compose down\"]

[gate]
# Proposed by `artel project check`:
# Not turned on, the check did not run `npm run lint`:
# quick = [\"npm run lint\"]
# Not turned on, a change of these files would wait for your answer:
# protect = [\"package.json\", \"compose.yaml\"]

# The gate belongs to a step of a workflow template and not to this file:
# Keep in mind, the check did not run `npm run test`.
# Keep in mind, the check did not run `npm run lint`.
# gate = [\"npm run test\", \"npm run lint\"]

# Files that look like secrets, Artel does not read `secret` of this section yet:
# [safety]
# secret = [\".env\"]
"
    );
    let settings = loaded(&draft);
    assert!(settings.worktree_section().is_empty());
    assert!(settings.quick_check().is_empty());
}

#[test]
fn accepted_settings_of_the_draft_are_read_by_the_daemon() {
    let draft = draft_of(NODE_PROJECT_WITH_A_STACK, &[".env"], &[], None);

    let settings = loaded(&with_accepted(
        &draft,
        &[
            "setup = [\"npm ci\", \"docker",
            "teardown = ",
            "copy = ",
            "quick = ",
            "protect = ",
        ],
    ));

    assert_eq!(
        texts(&settings, "setup"),
        ["npm ci", "docker compose up -d"]
    );
    assert_eq!(texts(&settings, "teardown"), ["docker compose down"]);
    assert_eq!(texts(&settings, "copy"), [".env"]);
    assert_eq!(settings.quick_check(), ["npm run lint"]);
    assert_eq!(settings.protected_paths(), ["package.json", "compose.yaml"]);
}

#[test]
fn text_of_the_human_stays_and_only_missing_settings_are_added_to_their_sections() {
    let config = "\
# My settings
turn_timeout = \"2h\"

[worktree]
setup = [
    \"make deps\", # my own
] # after the list

# about the gate
[gate]
timeout = \"20m\"

[decisions]
mode = \"ask\"";

    let draft = draft_after(
        green_runs_of_the_node_project(),
        NODE_PROJECT_WITH_A_STACK,
        &[],
        &[],
        Some(config),
    );

    assert_eq!(
        draft,
        "\
# My settings
turn_timeout = \"2h\"

[worktree]
setup = [
    \"make deps\", # my own
] # after the list
# Proposed by `artel project check`:
# Not turned on, the check never starts a stack by itself:
# teardown = [\"docker compose down\"]

# about the gate
[gate]
timeout = \"20m\"
# Proposed by `artel project check`:
quick = [\"npm run lint\"]
# Not turned on, a change of these files would wait for your answer:
# protect = [\"package.json\", \"compose.yaml\"]

[decisions]
mode = \"ask\"

# The gate belongs to a step of a workflow template and not to this file:
# gate = [\"npm run test\", \"npm run lint\"]
"
    );
    assert_eq!(without_added_lines(&draft, config), format!("{config}\n"));
    let settings = loaded(&with_accepted(&draft, &["teardown = "]));
    assert_eq!(texts(&settings, "setup"), ["make deps"]);
    assert_eq!(texts(&settings, "teardown"), ["docker compose down"]);
    assert_eq!(settings.quick_check(), ["npm run lint"]);
}

#[test]
fn setting_of_a_section_written_with_dots_gets_its_full_name() {
    let draft = draft_after(
        green_runs_of_the_node_project(),
        NODE_PROJECT_WITH_A_STACK,
        &[],
        &[],
        Some("worktree.setup = [\"make\"]\ngate.timeout = \"5m\"\nsync = \"merge\"\n"),
    );

    assert!(
        draft.starts_with(
            "worktree.setup = [\"make\"]\n\
             # Proposed by `artel project check`:\n\
             # Not turned on, the check never starts a stack by itself:\n\
             # worktree.teardown = [\"docker compose down\"]\n\
             gate.timeout = \"5m\"\n\
             # Proposed by `artel project check`:\n\
             gate.quick = [\"npm run lint\"]\n"
        ),
        "{draft}"
    );
    let settings = loaded(&with_accepted(&draft, &["worktree.teardown = "]));
    assert_eq!(texts(&settings, "setup"), ["make"]);
    assert_eq!(texts(&settings, "teardown"), ["docker compose down"]);
    assert_eq!(settings.quick_check(), ["npm run lint"]);
}

#[test]
fn setting_of_a_section_in_one_line_is_to_be_put_inside_its_braces() {
    let draft = draft_after(
        green_runs_of_the_node_project(),
        NODE_PROJECT_WITH_A_STACK,
        &[],
        &[],
        Some("gate = { timeout = \"5m\" }\n"),
    );

    assert!(
        draft.starts_with(
            "gate = { timeout = \"5m\" }\n\
             # Proposed by `artel project check`, to put inside the braces above:\n\
             # quick = [\"npm run lint\"]\n"
        ),
        "{draft}"
    );
    loaded(&draft);
}

#[test]
fn draft_taken_as_the_config_gets_nothing_twice() {
    let first_drafts = [
        draft_of(NODE_PROJECT_WITH_A_STACK, &[".env"], &[], None),
        draft_after(
            green_runs_of_the_node_project(),
            NODE_PROJECT_WITH_A_STACK,
            &[".env"],
            &[],
            None,
        ),
    ];

    for draft in first_drafts {
        assert_eq!(
            draft_of(NODE_PROJECT_WITH_A_STACK, &[".env"], &[], Some(&draft)),
            draft
        );
    }
}

#[test]
fn what_passed_in_both_copies_is_turned_on() {
    let draft = draft_after(
        green_runs_of_the_node_project(),
        NODE_PROJECT_WITH_A_STACK,
        &[".env"],
        &[],
        None,
    );

    assert_eq!(
        draft,
        "\
# Draft of config.toml, made by `artel project check`.
# A setting stays a comment until the check has seen it work in a working copy.

[worktree]
# Proposed by `artel project check`:
setup = [\"npm ci\"]
copy = [\".env\"]
# Not turned on, the check never starts a stack by itself:
# setup = [\"npm ci\", \"docker compose up -d\"]
# teardown = [\"docker compose down\"]

[gate]
# Proposed by `artel project check`:
quick = [\"npm run lint\"]
# Not turned on, a change of these files would wait for your answer:
# protect = [\"package.json\", \"compose.yaml\"]

# The gate belongs to a step of a workflow template and not to this file:
# gate = [\"npm run test\", \"npm run lint\"]

# Files that look like secrets, Artel does not read `secret` of this section yet:
# [safety]
# secret = [\".env\"]
"
    );
    let settings = loaded(&draft);
    assert_eq!(texts(&settings, "setup"), ["npm ci"]);
    assert_eq!(texts(&settings, "copy"), [".env"]);
    assert_eq!(settings.quick_check(), ["npm run lint"]);
}

#[test]
fn a_red_linter_stays_a_comment_that_names_the_copies_where_it_failed() {
    let red_runs_and_places = [
        (vec![2], "in the first copy"),
        (vec![5], "in the second copy"),
        (vec![2, 5], "in both copies"),
    ];

    for (red_runs, place) in red_runs_and_places {
        let mut commands = green_runs_of_the_node_project();
        for position in red_runs {
            commands[position] = failed(commands[position].clone());
        }

        let draft = draft_after(commands, NODE_PROJECT_WITH_A_STACK, &[], &[], None);

        assert!(
            draft.contains(&format!(
                "# Not turned on, `npm run lint` failed {place}:\n# quick = [\"npm run lint\"]\n"
            )),
            "{draft}"
        );
        assert!(
            draft.contains(&format!(
                "not to this file:\n\
                 # Keep in mind, `npm run lint` failed {place}.\n\
                 # gate = [\"npm run test\", \"npm run lint\"]\n"
            )),
            "{draft}"
        );
        assert!(loaded(&draft).quick_check().is_empty());
    }
}

#[test]
fn a_quick_check_longer_than_its_limit_stays_a_comment() {
    let mut commands = green_runs_of_the_node_project();
    commands[5] = lasted(MINUTE, commands[5].clone());
    let as_long_as_the_limit =
        draft_after(commands.clone(), NODE_PROJECT_WITH_A_STACK, &[], &[], None);
    commands[5] = lasted(MINUTE + 1, commands[5].clone());
    let longer = draft_after(commands, NODE_PROJECT_WITH_A_STACK, &[], &[], None);

    assert_eq!(
        loaded(&as_long_as_the_limit).quick_check(),
        ["npm run lint"]
    );
    assert!(
        longer.contains(
            "# Not turned on, it took longer than the limit of the quick check, `quick_timeout`:\n\
             # quick = [\"npm run lint\"]\n"
        ),
        "{longer}"
    );
}

#[test]
fn a_quick_check_outside_the_gate_is_judged_by_its_own_run() {
    let format_check = measured(FIRST, CheckStage::QuickCheck, "cargo fmt --all --check");
    let files = [("Cargo.toml", "[workspace]\n")];

    let green = draft_after(vec![format_check.clone()], &files, &[], &[], None);
    let red = draft_after(vec![failed(format_check)], &files, &[], &[], None);

    assert_eq!(loaded(&green).quick_check(), ["cargo fmt --all --check"]);
    assert!(
        red.contains("# Not turned on, `cargo fmt --all --check` failed in the first copy:\n"),
        "{red}"
    );
}

#[test]
fn a_count_of_tests_is_turned_on_only_when_it_printed_a_number() {
    let commands_and_files: [(&str, &[(&str, &str)]); 7] = [
        (
            "cargo test --workspace -- --list | grep -c ': test$'",
            &[("Cargo.toml", "[workspace]\n")],
        ),
        (
            "cargo nextest list --workspace --message-format oneline | grep -c ' '",
            &[
                ("Cargo.toml", "[workspace]\n"),
                (".config/nextest.toml", ""),
            ],
        ),
        (
            "bundle exec rspec --dry-run | awk '/^[0-9]+ examples?,/ {print $1}'",
            &[
                ("Gemfile", ""),
                ("Gemfile.lock", "GEM\n  specs:\n    rspec-core (3.13.6)\n"),
            ],
        ),
        (
            "npx vitest list | grep -c ' > '",
            &[(
                "package.json",
                r#"{ "devDependencies": { "vitest": "5" } }"#,
            )],
        ),
        (
            "pnpm exec vitest list | grep -c ' > '",
            &[
                ("package.json", r#"{ "dependencies": { "vitest": "5" } }"#),
                ("pnpm-lock.yaml", ""),
            ],
        ),
        (
            "yarn run vitest list | grep -c ' > '",
            &[
                (
                    "package.json",
                    r#"{ "devDependencies": { "vitest": "5" } }"#,
                ),
                ("yarn.lock", ""),
            ],
        ),
        (
            "bunx vitest list | grep -c ' > '",
            &[
                (
                    "package.json",
                    r#"{ "devDependencies": { "vitest": "5" } }"#,
                ),
                ("bun.lock", ""),
            ],
        ),
    ];

    for (command, files) in commands_and_files {
        let count = measured(FIRST, CheckStage::TestCount, command);
        let with_a_number = MeasuredCommand {
            tests: Some(12),
            ..count.clone()
        };

        let counted = draft_after(vec![with_a_number], files, &[], &[], None);
        let not_counted = draft_after(vec![count.clone()], files, &[], &[], None);
        let red = draft_after(vec![failed(count)], files, &[], &[], None);

        assert_eq!(loaded(&counted).test_count_command(), Some(command));
        assert!(
            not_counted.contains(&format!(
                "# Not turned on, `{command}` printed no number:\n# count = "
            )),
            "{not_counted}"
        );
        assert!(
            red.contains(&format!(
                "`{command}` failed in the first copy:\n# count = "
            )),
            "{red}"
        );
    }
}

#[test]
fn tests_that_no_command_can_count_get_no_proposal() {
    let draft = draft_of(NODE_PROJECT_WITH_A_STACK, &[], &[], None);

    assert!(!draft.contains("count = "), "{draft}");
}

#[test]
fn a_setup_is_judged_by_its_last_run_in_each_copy() {
    let beside_the_first = measured(SECOND, CheckStage::Setup, "npm ci");
    let alone = measured(SECOND, CheckStage::SetupAlone, "npm ci");
    let mut commands = green_runs_of_the_node_project();
    commands.truncate(3);
    commands.push(failed(beside_the_first));
    let mut commands_with_a_red_retry = commands.clone();
    commands.push(alone.clone());
    commands_with_a_red_retry.push(failed(alone));

    let passed_alone = draft_after(commands, NODE_PROJECT_WITH_A_STACK, &[], &[], None);
    let failed_alone = draft_after(
        commands_with_a_red_retry,
        NODE_PROJECT_WITH_A_STACK,
        &[],
        &[],
        None,
    );

    assert_eq!(texts(&loaded(&passed_alone), "setup"), ["npm ci"]);
    assert!(
        failed_alone.contains(
            "# Not turned on, `npm ci` failed in the second copy:\n# setup = [\"npm ci\"]\n"
        ),
        "{failed_alone}"
    );
}

#[test]
fn a_time_over_half_of_a_limit_is_doubled_and_rounded_up_to_a_minute() {
    let mut commands = green_runs_of_the_node_project();
    commands[1] = lasted(
        7 * MINUTE + 30 * SECOND_IN_MILLISECONDS,
        commands[1].clone(),
    );
    commands[3] = lasted(15 * MINUTE, commands[3].clone());
    let half_of_the_limits =
        draft_after(commands.clone(), NODE_PROJECT_WITH_A_STACK, &[], &[], None);
    commands[1] = lasted(8 * MINUTE + 1, commands[1].clone());
    commands[3] = lasted(16 * MINUTE, commands[3].clone());
    let over_half = draft_after(commands, NODE_PROJECT_WITH_A_STACK, &[], &[], None);

    assert!(
        !half_of_the_limits.contains("timeout"),
        "{half_of_the_limits}"
    );
    let settings = loaded(&over_half);
    assert_eq!(settings.gate_timeout().as_secs(), 17 * 60);
    assert_eq!(settings.copy_script_timeout().as_secs(), 32 * 60);
}

#[test]
fn the_limit_that_stopped_a_command_is_doubled_only_in_a_comment() {
    let mut commands = green_runs_of_the_node_project();
    commands[1] = stopped_at_the_limit(lasted(15 * MINUTE, commands[1].clone()));

    let draft = draft_after(commands, NODE_PROJECT_WITH_A_STACK, &[], &[], None);

    assert!(
        draft.contains(
            "# Not turned on, `npm run test` was stopped at its time limit and may need even more:\n\
             # timeout = \"30m\"\n"
        ),
        "{draft}"
    );
    assert!(
        draft.contains(
            "# Keep in mind, `npm run test` was stopped at its time limit in the first copy.\n"
        ),
        "{draft}"
    );
    assert_eq!(loaded(&draft).gate_timeout().as_secs(), 15 * 60);
}

#[test]
fn a_limit_of_the_human_stays_even_when_a_command_took_over_half_of_it() {
    let mut commands = green_runs_of_the_node_project();
    commands[1] = lasted(14 * MINUTE, commands[1].clone());
    let config = "[gate]\ntimeout = \"15m\"\n";

    let draft = draft_after(commands, NODE_PROJECT_WITH_A_STACK, &[], &[], Some(config));

    assert!(draft.starts_with(config), "{draft}");
    assert_eq!(draft.matches("timeout = ").count(), 1, "{draft}");
}

#[test]
fn files_that_can_weaken_the_gate_are_proposed_for_protection() {
    let draft = draft_of(
        &[
            ("tests/cart.rs", ""),
            ("web/spec/cart_spec.rb", ""),
            ("src/cart.test.ts", ""),
            ("web/spec/cart.spec.ts", ""),
            ("Makefile", "test:\n\ttrue\n"),
            (".github/workflows/ci.yml", ""),
            (".gitlab-ci.yml", ""),
            ("src/latest.rs", ""),
        ],
        &[],
        &[],
        None,
    );

    let settings = loaded(&with_accepted(&draft, &["protect = "]));
    assert_eq!(
        settings.protected_paths(),
        [
            "tests/**",
            "**/spec/**",
            "**/*.test.*",
            "Makefile",
            ".gitlab-ci.yml",
            ".github/workflows/**",
        ]
    );
}

#[test]
fn secrets_are_only_a_comment_and_are_recognized_by_name() {
    let draft = draft_of(&[], &["config/server.key", "notes.txt"], &[], None);

    assert!(
        draft.contains("# [safety]\n# secret = [\"config/server.key\"]\n"),
        "{draft}"
    );
    loaded(&draft);
    let secrets = [
        ".env",
        ".env.local",
        ".npmrc",
        "certs/ca.pem",
        "certs/client.P12",
        "certs/store.pfx",
        "config/credentials.json",
        "home/.netrc",
        "secrets/database.txt",
    ];
    assert_eq!(secrets_among(secrets), secrets);
    assert!(secrets_among(["keyboard.md", "src/environment.rs", "my-secrets.md"]).is_empty());
}

#[test]
fn instruction_file_in_git_is_not_copied() {
    let draft = draft_of(
        &[],
        &["CLAUDE.md"],
        &[
            instructions("AGENTS.md", "Rules\n"),
            InstructionFile {
                is_in_git: false,
                ..instructions("CLAUDE.md", "Rules\n")
            },
        ],
        None,
    );

    assert!(draft.contains("# copy = [\"CLAUDE.md\"]\n"), "{draft}");
}

#[test]
fn repository_without_findings_leaves_the_config_as_it_was() {
    let config = "sync = \"ask\"\n";

    assert_eq!(draft_of(&[], &[], &[], Some(config)), config);
}

fn draft_with_variables(names: &[&str], config_of_the_human: Option<&str>) -> String {
    let variables_not_passed: Vec<MentionedVariable> = names
        .iter()
        .map(|name| MentionedVariable {
            name: (*name).to_owned(),
            file: "config/database.yml".to_owned(),
        })
        .collect();
    ConfigDraft {
        files: &committed(&[]),
        found_commands: &found_in(&[]),
        needed_files: &[],
        instruction_files: &[],
        secrets: &[".env".to_owned()],
        variables_not_passed: &variables_not_passed,
    }
    .text(
        config_of_the_human,
        &RunsOfTheCheck {
            timing: &TimingPoint {
                state: PointState::Ok,
                limits: None,
                commands: Vec::new(),
            },
            quick_check_limit_milliseconds: MINUTE,
            copies_got_the_files_of_the_draft: false,
        },
    )
    .unwrap()
}

#[test]
fn variables_the_check_went_without_are_proposed_in_a_comment() {
    let draft = draft_with_variables(&["DATABASE_URL", "QUEUE_URL"], None);

    assert_eq!(
        draft,
        "\
# Draft of config.toml, made by `artel project check`.
# A setting stays a comment until the check has seen it work in a working copy.

[safety]
# Proposed by `artel project check`:
# Not turned on, the check went without these variables:
# env = [\"DATABASE_URL\", \"QUEUE_URL\"]

# Files that look like secrets, Artel does not read `secret` of this section yet:
# [safety]
# secret = [\".env\"]
"
    );
    assert!(loaded(&draft).environment_variables().is_empty());
    assert_eq!(
        loaded(&with_accepted(&draft, &["env = "])).environment_variables(),
        ["DATABASE_URL", "QUEUE_URL"]
    );
    assert_eq!(
        draft_with_variables(&["DATABASE_URL", "QUEUE_URL"], Some(&draft)),
        draft
    );
}

#[test]
fn list_of_the_human_is_not_touched_by_the_draft() {
    for config in [
        "[safety]\nenv = [\"CACHE_URL\"] # my own\n",
        "[safety]\nenv = []\n",
        "safety = { env = [\"CACHE_URL\"] }\n",
        "safety.env = [\"CACHE_URL\"]\n",
    ] {
        let draft = draft_with_variables(&["DATABASE_URL"], Some(config));

        assert!(draft.starts_with(config), "{draft}");
        assert!(!draft.contains("DATABASE_URL"), "{draft}");
    }
}

#[test]
fn variables_are_proposed_inside_the_section_the_human_already_has() {
    let beside_the_section = draft_with_variables(&["DATABASE_URL"], Some("[safety]\n"));
    let in_one_line = draft_with_variables(&["DATABASE_URL"], Some("safety = {}\n"));

    assert!(
        beside_the_section.starts_with(
            "[safety]\n\
             # Proposed by `artel project check`:\n\
             # Not turned on, the check went without these variables:\n\
             # env = [\"DATABASE_URL\"]\n"
        ),
        "{beside_the_section}"
    );
    assert!(
        in_one_line.starts_with(
            "safety = {}\n\
             # Proposed by `artel project check`, to put inside the braces above:\n\
             # Not turned on, the check went without these variables:\n\
             # env = [\"DATABASE_URL\"]\n"
        ),
        "{in_one_line}"
    );
    for draft in [beside_the_section, in_one_line] {
        assert!(loaded(&draft).environment_variables().is_empty());
    }
}
