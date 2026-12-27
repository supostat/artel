mod committed_repository;

use std::fs;

use artel_core::data_directory::DataDirectory;
use artel_core::readiness::{ConfigDraft, InstructionFile, secrets_among};
use artel_core::settings::{ProjectSettings, SharedSettings};
use artel_worktree::CopySettings;
use committed_repository::{committed, found_in, instructions};

const NODE_PROJECT_WITH_A_STACK: &[(&str, &str)] = &[
    (
        "package.json",
        r#"{ "scripts": { "test": "vitest run", "lint": "eslint ." } }"#,
    ),
    ("package-lock.json", "{}"),
    ("compose.yaml", "services: {}\n"),
];

fn draft_of(
    files: &[(&str, &str)],
    needed_files: &[&str],
    instruction_files: &[InstructionFile],
    config_of_the_human: Option<&str>,
) -> String {
    let needed_files: Vec<String> = needed_files.iter().map(|file| (*file).to_owned()).collect();
    ConfigDraft {
        files: &committed(files),
        found_commands: &found_in(files),
        needed_files: &needed_files,
        instruction_files,
        secrets: &secrets_among(needed_files.iter().map(String::as_str)),
    }
    .text(config_of_the_human)
    .unwrap()
}

fn loaded(config: &str) -> ProjectSettings {
    let temporary_directory = tempfile::tempdir().unwrap();
    let shared_settings = SharedSettings::load(
        &temporary_directory.path().join("config"),
        temporary_directory.path(),
    )
    .unwrap();
    let project_directory = DataDirectory::at(temporary_directory.path().join("data"))
        .project_directory("demo")
        .unwrap();
    let config_file = project_directory.config_file();
    fs::create_dir_all(config_file.parent().unwrap()).unwrap();
    fs::write(config_file, config).unwrap();
    let settings = ProjectSettings::load(&project_directory, &shared_settings)
        .unwrap_or_else(|refusal| panic!("{refusal}\n{config}"));
    CopySettings::from_section(settings.worktree_section())
        .unwrap_or_else(|refusal| panic!("{refusal}\n{config}"));
    settings
}

fn with_accepted(draft: &str, settings: &[&str]) -> String {
    draft
        .lines()
        .map(|line| {
            let setting = line.strip_prefix("# ").unwrap_or(line);
            let is_accepted = settings
                .iter()
                .any(|accepted| setting.starts_with(&format!("{accepted} = ")));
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
fn draft_without_a_config_proposes_what_was_found_as_comments() {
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
# setup = [\"npm ci\", \"docker compose up -d\"]
# teardown = [\"docker compose down\"]
# copy = [\".env\", \"CLAUDE.md\"]

[gate]
# Proposed by `artel project check`:
# quick = [\"npm run lint\"]

# The gate belongs to a step of a workflow template and not to this file:
# gate = [\"npm run test\", \"npm run lint\"]

# Files that look like secrets, Artel does not read this section yet:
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
        &["setup", "teardown", "copy", "quick"],
    ));

    assert_eq!(
        texts(&settings, "setup"),
        ["npm ci", "docker compose up -d"]
    );
    assert_eq!(texts(&settings, "teardown"), ["docker compose down"]);
    assert_eq!(texts(&settings, "copy"), [".env"]);
    assert_eq!(settings.quick_check(), ["npm run lint"]);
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

    let draft = draft_of(NODE_PROJECT_WITH_A_STACK, &[], &[], Some(config));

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
# teardown = [\"docker compose down\"]

# about the gate
[gate]
timeout = \"20m\"
# Proposed by `artel project check`:
# quick = [\"npm run lint\"]

[decisions]
mode = \"ask\"

# The gate belongs to a step of a workflow template and not to this file:
# gate = [\"npm run test\", \"npm run lint\"]
"
    );
    assert_eq!(without_added_lines(&draft, config), format!("{config}\n"));
    let settings = loaded(&with_accepted(&draft, &["teardown", "quick"]));
    assert_eq!(texts(&settings, "setup"), ["make deps"]);
    assert_eq!(texts(&settings, "teardown"), ["docker compose down"]);
    assert_eq!(settings.quick_check(), ["npm run lint"]);
}

#[test]
fn setting_of_a_section_written_with_dots_gets_its_full_name() {
    let draft = draft_of(
        NODE_PROJECT_WITH_A_STACK,
        &[],
        &[],
        Some("worktree.setup = [\"make\"]\nsync = \"merge\"\n"),
    );

    assert!(
        draft.starts_with(
            "worktree.setup = [\"make\"]\n\
             # Proposed by `artel project check`:\n\
             # worktree.teardown = [\"docker compose down\"]\n\
             sync = \"merge\"\n"
        ),
        "{draft}"
    );
    let settings = loaded(&with_accepted(&draft, &["worktree.teardown", "quick"]));
    assert_eq!(texts(&settings, "setup"), ["make"]);
    assert_eq!(texts(&settings, "teardown"), ["docker compose down"]);
    assert_eq!(settings.quick_check(), ["npm run lint"]);
}

#[test]
fn setting_of_a_section_in_one_line_is_to_be_put_inside_its_braces() {
    let draft = draft_of(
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
    let draft = draft_of(NODE_PROJECT_WITH_A_STACK, &[".env"], &[], None);

    assert_eq!(
        draft_of(NODE_PROJECT_WITH_A_STACK, &[".env"], &[], Some(&draft)),
        draft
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
