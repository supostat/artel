mod committed_repository;

use artel_core::readiness::{
    StackNameSources, copies_would_share_the_stack, differences_from_the_checked_commands,
};
use artel_proto::{FixedStackName, StackNamePlace};
use committed_repository::{committed, instructions};

fn commands(commands: &[&str]) -> Vec<String> {
    commands
        .iter()
        .map(|command| (*command).to_owned())
        .collect()
}

fn differences(text: &str, checked_commands: &[&str]) -> Vec<String> {
    differences_from_the_checked_commands(
        &[instructions("CLAUDE.md", text)],
        &commands(checked_commands),
    )
    .into_iter()
    .map(|difference| difference.command)
    .collect()
}

fn fixed_name(
    environment_of_the_daemon: Option<&str>,
    env_file_of_the_copy: Option<&str>,
    files: &[(&str, &str)],
) -> Option<FixedStackName> {
    StackNameSources {
        environment_of_the_daemon,
        env_file_of_the_copy,
        files: &committed(files),
    }
    .fixed_name()
}

#[test]
fn other_test_command_is_a_difference_and_names_its_file() {
    let found = differences_from_the_checked_commands(
        &[
            instructions("AGENTS.md", "Run `make test`.\n"),
            instructions(
                "CLAUDE.md",
                "# Tests\n\n```bash\n# all of them\n$ cargo test --workspace\n```\n\nThen `cargo clippy -q`.\n",
            ),
        ],
        &commands(&["cargo nextest run --workspace", "cargo clippy --workspace"]),
    );

    let found: Vec<(&str, &str)> = found
        .iter()
        .map(|difference| (difference.file.as_str(), difference.command.as_str()))
        .collect();
    assert_eq!(
        found,
        [("AGENTS.md", "make test"), ("CLAUDE.md", "cargo test")]
    );
}

#[test]
fn same_tool_and_action_with_other_flags_is_not_a_difference() {
    for (instruction, checked_command) in [
        (
            "cargo nextest run -p <crate> -E 'binary(=<file>)'",
            "cargo nextest run --workspace",
        ),
        ("cargo +nightly --locked test --doc", "cargo test"),
        ("cargo t", "cargo test --workspace"),
        ("npm test -- --watch", "npm run test"),
        ("pnpm --filter web test", "pnpm run test"),
        ("yarn workspace web lint", "yarn run lint"),
        ("npx --yes eslint src", "pnpm exec eslint ."),
        (
            "RAILS_ENV=test bin/rails test test/models",
            "bin/rails test",
        ),
        (
            "bundle exec rspec spec/models",
            "bin/rspec --format progress",
        ),
        ("make -j4 build", "make build"),
        ("bun lint", "bun run lint"),
        ("cd web && npm run build", "npm run build"),
    ] {
        let text = format!("Use `{instruction}`.\n");

        assert!(
            differences(&text, &[checked_command]).is_empty(),
            "{instruction}: {:?}",
            differences(&text, &[checked_command])
        );
        assert_eq!(differences(&text, &[]).len(), 1, "{instruction}");
    }
}

#[test]
fn script_with_another_name_and_the_own_runner_of_bun_are_differences() {
    assert_eq!(
        differences("`pnpm test:e2e` and `pnpm typecheck`\n", &["pnpm run test"]),
        ["pnpm test:e2e", "pnpm typecheck"]
    );
    assert_eq!(differences("`bun test`\n", &["bun run test"]), ["bun test"]);
}

#[test]
fn prose_and_commands_with_another_purpose_are_not_compared() {
    let text = "\
Never run cargo test by hand.

```bash
git commit -m \"make test pass\"
cargo run -- test
make deploy
docker compose up -d
npm install
```

See `target/`, `cargo doc` and `src/test.rs`.
";

    assert!(
        differences(text, &["cargo nextest run"]).is_empty(),
        "{:?}",
        differences(text, &["cargo nextest run"])
    );
}

#[test]
fn difference_repeated_in_one_file_is_named_once() {
    assert_eq!(
        differences(
            "`cargo test -p one` or `cargo test -p two`\n~~~\ncargo test\n~~~\n",
            &["cargo nextest run"]
        ),
        ["cargo test"]
    );
}

#[test]
fn name_at_the_start_of_a_line_of_the_compose_file_is_fixed() {
    assert_eq!(
        fixed_name(
            None,
            None,
            &[(
                "compose.yaml",
                "# stack\nname: \"shop\" # fixed\nservices: {}\n"
            )]
        ),
        Some(FixedStackName {
            name: "shop".to_owned(),
            place: StackNamePlace::ComposeFile {
                file: "compose.yaml".to_owned(),
            },
        })
    );
    assert_eq!(
        fixed_name(
            None,
            None,
            &[(
                "docker-compose.yml",
                "services:\n  web:\n    name: web\nvolumes:\n  data:\n    name: shop-data\n"
            )]
        ),
        None
    );
    assert_eq!(
        fixed_name(None, None, &[("web/compose.yaml", "name: shop\n")]),
        None
    );
}

#[test]
fn variable_of_the_daemon_goes_before_the_env_file_and_the_env_file_before_the_compose_file() {
    let files = [("compose.yaml", "name: from-compose\n")];
    let env_file = "TOKEN=secret\nexport COMPOSE_PROJECT_NAME='from-env' # local\n";

    let from_the_daemon = fixed_name(Some("from-daemon"), Some(env_file), &files).unwrap();
    let from_the_env_file = fixed_name(Some(""), Some(env_file), &files).unwrap();
    let from_the_compose_file = fixed_name(
        None,
        Some("COMPOSE_PROJECT_NAME=\n# COMPOSE_PROJECT_NAME=x\n"),
        &files,
    )
    .unwrap();

    assert_eq!(from_the_daemon.name, "from-daemon");
    assert_eq!(
        from_the_daemon.place,
        StackNamePlace::EnvironmentOfTheDaemon
    );
    assert_eq!(from_the_env_file.name, "from-env");
    assert_eq!(from_the_env_file.place, StackNamePlace::EnvFile);
    assert_eq!(from_the_compose_file.name, "from-compose");
}

#[test]
fn copies_share_the_stack_only_when_the_teardown_would_stop_it() {
    let name = fixed_name(None, None, &[("compose.yaml", "name: shop\n")]);
    let teardown = commands(&["docker compose down -v"]);

    assert!(copies_would_share_the_stack(name.as_ref(), &teardown));
    assert!(!copies_would_share_the_stack(name.as_ref(), &[]));
    assert!(!copies_would_share_the_stack(None, &teardown));
}
