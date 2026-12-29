mod committed_repository;

use std::fs;
use std::io;
use std::path::Path;

use artel_core::data_directory::{AcceptedFiles, DataDirectory, ProjectDirectory};
use artel_core::readiness::{CommittedFiles, FoundCommands, ProjectGates};
use artel_core::settings::{ProjectSettings, SharedSettings};
use artel_proto::{CommandKind, CommandSource, FoundCommand};
use committed_repository::{committed, found_in, gate_of};
use tempfile::TempDir;

const PACKAGE_WITH_ALL_SCRIPTS: &str =
    r#"{ "scripts": { "build": "vite build", "test": "vitest run", "lint": "eslint ." } }"#;

const SHARED_CONFIG: &str = r#"
[agents.claude]
kind = "acp"
command = ["claude-acp"]

[roles]
implement = ["claude"]
"#;

struct ProjectWithTemplates {
    _temporary_directory: TempDir,
    data_directory: DataDirectory,
    project_directory: ProjectDirectory,
    settings: ProjectSettings,
}

impl ProjectWithTemplates {
    fn new(templates: &[(&str, &str)]) -> Self {
        let temporary_directory = tempfile::tempdir().unwrap();
        let config_directory = temporary_directory.path().join("config");
        fs::create_dir_all(&config_directory).unwrap();
        fs::write(config_directory.join("config.toml"), SHARED_CONFIG).unwrap();
        let shared_settings =
            SharedSettings::load(&config_directory, temporary_directory.path()).unwrap();
        let data_directory =
            DataDirectory::initialize(temporary_directory.path().join("data")).unwrap();
        let project_directory = data_directory.project_directory("demo").unwrap();
        let accepted_files = AcceptedFiles::taken_from_the_disk(&data_directory).unwrap();
        let settings =
            ProjectSettings::load(&project_directory, &shared_settings, &accepted_files).unwrap();
        fs::create_dir_all(project_directory.workflows_directory()).unwrap();
        for (file, template) in templates {
            fs::write(project_directory.workflows_directory().join(file), template).unwrap();
        }
        Self {
            _temporary_directory: temporary_directory,
            data_directory,
            project_directory,
            settings,
        }
    }

    fn gates(&self) -> ProjectGates {
        let accepted_files = AcceptedFiles::taken_from_the_disk(&self.data_directory).unwrap();
        ProjectGates::read(
            &self.project_directory,
            &accepted_files,
            self.settings.roles(),
        )
        .unwrap()
    }
}

fn found_with_templates(templates: &[(&str, &str)], files: &[(&str, &str)]) -> FoundCommands {
    FoundCommands::search(
        &committed(files),
        ProjectWithTemplates::new(templates).gates(),
    )
}

fn sources_of(found_commands: &FoundCommands) -> Vec<CommandSource> {
    found_commands
        .gate()
        .iter()
        .map(|found| found.source)
        .collect()
}

#[test]
fn every_kind_comes_from_the_first_source_that_has_it() {
    let found = found_in(&[
        ("Makefile", "test: deps\n\tcargo test\n"),
        ("justfile", "test:\n    just-test\nlint:\n    just-lint\n"),
        ("package.json", PACKAGE_WITH_ALL_SCRIPTS),
        ("Cargo.toml", "[workspace]\n"),
    ]);

    assert_eq!(gate_of(&found), ["npm run build", "make test", "just lint"]);
    assert_eq!(
        sources_of(&found),
        [
            CommandSource::PackageScripts,
            CommandSource::Makefile,
            CommandSource::Justfile,
        ]
    );
    assert_eq!(found.gate()[1].kinds, [CommandKind::Tests]);
}

#[test]
fn assignments_and_recipe_lines_of_a_makefile_are_not_targets() {
    let found = found_in(&[(
        "Makefile",
        "test := unit\nlint = a:b\n.PHONY: build\nall: build\n\ttest: no\n# lint: no\nfmt check:\n",
    )]);

    assert!(found.gate().is_empty(), "{:?}", found.gate());

    let found = found_in(&[("Makefile", "build test: deps\nlint:: deps\n")]);

    assert_eq!(gate_of(&found), ["make build", "make test", "make lint"]);
}

#[test]
fn recipe_with_a_required_argument_is_not_offered() {
    let found = found_in(&[(
        "justfile",
        "set shell := ['sh']\nbuild target:\n    build {{target}}\n\
         @test filter=':all' *flags: deps\n    run\nlint := 'no'\n",
    )]);

    assert_eq!(gate_of(&found), ["just test"]);
}

#[test]
fn lock_file_names_the_package_manager_and_the_installation() {
    for (lock, text, run, installation) in [
        (
            "pnpm-lock.yaml",
            "lockfileVersion: '9.0'\n",
            "pnpm run test",
            "pnpm install --frozen-lockfile",
        ),
        (
            "yarn.lock",
            "# yarn lockfile v1\n",
            "yarn run test",
            "yarn install --frozen-lockfile",
        ),
        (
            "yarn.lock",
            "# generated\n\n__metadata:\n  version: 8\n",
            "yarn run test",
            "yarn install --immutable",
        ),
        (
            "bun.lock",
            "{}\n",
            "bun run test",
            "bun install --frozen-lockfile",
        ),
        ("package-lock.json", "{}\n", "npm run test", "npm ci"),
        ("README.md", "no lock\n", "npm run test", "npm install"),
    ] {
        let found = found_in(&[("package.json", PACKAGE_WITH_ALL_SCRIPTS), (lock, text)]);

        assert_eq!(gate_of(&found)[1], run, "{lock}");
        assert_eq!(found.setup(), [installation], "{lock}");
        assert_eq!(found.quick(), [gate_of(&found)[2]], "{lock}");
    }
}

#[test]
fn stub_of_npm_init_is_not_a_test_command() {
    let found = found_in(&[(
        "package.json",
        r#"{ "scripts": { "test": "echo \"Error: no test specified\" && exit 1" } }"#,
    )]);

    assert!(found.gate().is_empty(), "{:?}", found.gate());
    assert!(found.lack(CommandKind::Tests));
}

#[test]
fn package_file_that_is_not_json_is_named_and_the_search_goes_on() {
    let found = found_in(&[
        ("package.json", "{ scripts: }"),
        ("Cargo.toml", "[workspace]\n"),
    ]);

    assert_eq!(found.unreadable_sources()[0].file, "package.json");
    assert!(found.setup().is_empty(), "{:?}", found.setup());
    assert_eq!(gate_of(&found)[1], "cargo test --workspace");
}

#[test]
fn rust_tests_go_through_nextest_only_with_its_config() {
    let without_nextest = found_in(&[("Cargo.toml", "[workspace]\n")]);
    let with_nextest = found_in(&[
        ("Cargo.toml", "[workspace]\n"),
        (".config/nextest.toml", "[profile.default]\n"),
    ]);

    assert_eq!(
        gate_of(&without_nextest),
        [
            "cargo build --workspace",
            "cargo test --workspace",
            "cargo clippy --workspace --all-targets",
        ]
    );
    assert_eq!(gate_of(&with_nextest)[1], "cargo nextest run --workspace");
    assert_eq!(with_nextest.quick(), ["cargo fmt --all --check"]);
    assert!(with_nextest.setup().is_empty());
}

#[test]
fn root_of_artel_itself_gets_its_commands() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let paths = [
        "Cargo.toml",
        ".config/nextest.toml",
        "crates/artel-core/Cargo.toml",
    ]
    .map(str::to_owned)
    .into();
    let files =
        CommittedFiles::read(paths, |path| fs::read_to_string(root.join(path)).map(Some)).unwrap();

    let found = FoundCommands::search(&files, ProjectGates::default());

    assert!(root.join(".config/nextest.toml").exists());
    assert_eq!(
        gate_of(&found),
        [
            "cargo build --workspace",
            "cargo nextest run --workspace",
            "cargo clippy --workspace --all-targets",
        ]
    );
    assert!(!found.lack(CommandKind::Linter));
    assert!(found.build_files_in_subdirectories().is_empty());
}

#[test]
fn gems_in_the_lock_decide_what_a_ruby_project_runs() {
    const LOCK_WITH_RSPEC: &str = "\
GEM
  specs:
    rspec-core (3.13.0)
    rspec-rails (7.0.0)
    rubocop (1.60.0)
";
    let rails_program = ("bin/rails", "#!/usr/bin/env ruby\n");
    let rails_test = ("test/models/user_test.rb", "class UserTest\n");

    let with_rspec = found_in(&[
        ("Gemfile", "gem 'rspec'\n"),
        ("Gemfile.lock", LOCK_WITH_RSPEC),
        rails_program,
        rails_test,
    ]);
    let without_rspec = found_in(&[
        ("Gemfile", "gem 'rails'\n"),
        ("Gemfile.lock", "GEM\n  specs:\n    rubocop-rails (2.0.0)\n"),
        rails_program,
        rails_test,
    ]);
    let without_tests = found_in(&[("Gemfile", "gem 'rails'\n"), rails_program]);

    assert_eq!(
        gate_of(&with_rspec),
        ["bundle exec rspec", "bundle exec rubocop"]
    );
    assert_eq!(with_rspec.setup(), ["bundle install"]);
    assert_eq!(with_rspec.quick(), ["bundle exec rubocop"]);
    assert_eq!(gate_of(&without_rspec), ["bin/rails test"]);
    assert!(without_rspec.lack(CommandKind::Linter));
    assert!(without_tests.gate().is_empty());
}

#[test]
fn build_files_of_subdirectories_are_named_when_the_root_has_no_tests() {
    let found = found_in(&[
        ("README.md", "Demo\n"),
        ("web/package.json", PACKAGE_WITH_ALL_SCRIPTS),
        ("api/Cargo.toml", "[package]\n"),
        ("api/src/main.rs", "fn main() {}\n"),
    ]);

    assert!(found.gate().is_empty(), "{:?}", found.gate());
    assert!(found.lack(CommandKind::Tests));
    assert!(found.lack(CommandKind::Linter));
    assert_eq!(
        found.build_files_in_subdirectories(),
        ["api/Cargo.toml", "web/package.json"]
    );
    assert!(found_in(&[]).build_files_in_subdirectories().is_empty());
}

#[test]
fn gates_of_the_project_templates_come_before_the_files_of_the_repository() {
    let found = found_with_templates(
        &[
            (
                "feature.toml",
                r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Plan."
gate = ["test -f PLAN.md"]
base_gate = false

[[step]]
id = "implement"
instruction = "Implement."
gate = ["cargo build && cargo test", "./scripts/check.sh"]
"#,
            ),
            (
                "bug.toml",
                r#"
name = "bug"

[[step]]
id = "fix"
instruction = "Fix."
gate = ["./scripts/check.sh", "bundle exec rubocop"]
"#,
            ),
            ("notes.md", "not a template\n"),
        ],
        &[("Makefile", "test:\n\ttrue\n")],
    );

    assert_eq!(
        found.gate(),
        [
            FoundCommand {
                command: "./scripts/check.sh".to_owned(),
                kinds: Vec::new(),
                source: CommandSource::WorkflowTemplate,
            },
            FoundCommand {
                command: "bundle exec rubocop".to_owned(),
                kinds: vec![CommandKind::Linter],
                source: CommandSource::WorkflowTemplate,
            },
            FoundCommand {
                command: "cargo build && cargo test".to_owned(),
                kinds: vec![CommandKind::Build, CommandKind::Tests],
                source: CommandSource::WorkflowTemplate,
            },
        ]
    );
    assert!(found.unreadable_sources().is_empty());
}

#[test]
fn unknown_command_of_a_template_leaves_open_whether_tests_are_missing() {
    let template_with = |command: &str| {
        format!(
            "name = \"bug\"\n[[step]]\nid = \"fix\"\ninstruction = \"Fix.\"\ngate = [\"{command}\"]\n"
        )
    };

    let unknown = found_with_templates(&[("bug.toml", &template_with("./check.sh"))], &[]);
    let only_a_linter = found_with_templates(&[("bug.toml", &template_with("npx eslint ."))], &[]);

    assert!(!unknown.lack(CommandKind::Tests));
    assert!(only_a_linter.lack(CommandKind::Tests));
}

#[test]
fn broken_template_is_named_with_its_error_and_the_search_goes_on() {
    let found = found_with_templates(
        &[("broken.toml", "name = \"broken\"\nstep = []\n")],
        &[("Makefile", "test:\n\ttrue\n")],
    );

    let unreadable = &found.unreadable_sources()[0];
    assert_eq!(unreadable.file, "workflows/broken.toml");
    assert!(
        unreadable.reason.contains("at least one step"),
        "{unreadable:?}"
    );
    assert_eq!(gate_of(&found), ["make test"]);
}

#[test]
fn project_without_a_directory_of_templates_has_no_gates() {
    let project = ProjectWithTemplates::new(&[]);
    fs::remove_dir(project.project_directory.workflows_directory()).unwrap();

    assert_eq!(project.gates(), ProjectGates::default());
}

#[test]
fn failure_to_read_a_file_stops_the_search() {
    let paths = ["Makefile".to_owned()].into();

    let refusal = CommittedFiles::read(paths, |path| {
        Err::<Option<String>, _>(io::Error::other(path.to_owned()))
    })
    .unwrap_err();

    assert_eq!(refusal.to_string(), "Makefile");
}
