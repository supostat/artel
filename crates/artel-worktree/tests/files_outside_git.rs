mod demo_repository;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use artel_worktree::{FilesOutsideGit, NeedOfAFile, NeededFile};
use demo_repository::{DemoRepository, commit_everything, git, write};

fn files_outside_git(repository: &DemoRepository) -> FilesOutsideGit {
    repository
        .copies("")
        .checked_commit()
        .unwrap()
        .files_outside_git()
        .unwrap()
}

fn needed_because_of_a_sample(path: &str, sample: &str) -> NeededFile {
    NeededFile {
        path: path.to_owned(),
        need: NeedOfAFile::SampleInGit {
            sample: sample.to_owned(),
        },
    }
}

fn needed_because_of_a_mention(path: &str, file: &str) -> NeededFile {
    NeededFile {
        path: path.to_owned(),
        need: NeedOfAFile::MentionedIn {
            file: file.to_owned(),
        },
    }
}

fn set_mode(directory: &Path, mode: u32) {
    fs::set_permissions(directory, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn file_with_a_sample_in_git_is_needed() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    for sample in [
        ".env.example",
        "config/database.yml.sample",
        "config/keys.toml.template",
        "config/local.example.json",
        "phpunit.xml.dist",
    ] {
        write(&main_copy.join(sample), "sample\n");
    }
    commit_everything(&main_copy, "Add the samples");
    for file in [
        ".env",
        "config/database.yml",
        "config/keys.toml",
        "config/local.json",
        "phpunit.xml",
    ] {
        write(&main_copy.join(file), "local value\n");
    }

    let files = files_outside_git(&repository);

    assert_eq!(
        files.needed(),
        [
            needed_because_of_a_sample(".env", ".env.example"),
            needed_because_of_a_sample("config/database.yml", "config/database.yml.sample"),
            needed_because_of_a_sample("config/keys.toml", "config/keys.toml.template"),
            needed_because_of_a_sample("config/local.json", "config/local.example.json"),
            needed_because_of_a_sample("phpunit.xml", "phpunit.xml.dist"),
        ]
    );
    assert!(files.others().is_empty(), "{:?}", files.others());
}

#[test]
fn file_named_in_the_commit_is_needed_and_lists_of_ignored_files_do_not_name_it() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    write(
        &main_copy.join(".gitignore"),
        "settings.local.toml\nnotes.txt\n",
    );
    write(&main_copy.join("web/.dockerignore"), "notes.txt\n");
    write(
        &main_copy.join("src/app.txt"),
        "reads config/settings.local.toml.\n",
    );
    commit_everything(&main_copy, "Read the local settings");
    write(&main_copy.join("config/settings.local.toml"), "port = 1\n");
    write(&main_copy.join("notes.txt"), "private\n");

    let files = files_outside_git(&repository);

    assert_eq!(
        files.needed(),
        [needed_because_of_a_mention(
            "config/settings.local.toml",
            "src/app.txt"
        )]
    );
    assert_eq!(files.others(), ["notes.txt"]);
    assert_eq!(files.places_of_the_others(), ["notes.txt"]);
}

#[test]
fn file_in_a_directory_outside_git_is_needed_only_when_its_path_is_named() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    write(
        &main_copy.join("src/app.txt"),
        "The App writes notes.txt and reads $ROOT/config/settings.toml.\n",
    );
    commit_everything(&main_copy, "Read the settings");
    write(&main_copy.join("config/settings.toml"), "port = 1\n");
    write(&main_copy.join("cache/5bdf68dd/App"), "built\n");
    write(&main_copy.join("cache/config/settings.toml"), "port = 2\n");
    write(&main_copy.join("results/notes.txt"), "of the last run\n");

    let files = files_outside_git(&repository);

    assert_eq!(
        files.needed(),
        [needed_because_of_a_mention(
            "config/settings.toml",
            "src/app.txt"
        )]
    );
    assert_eq!(files.places_of_the_others(), ["cache/", "results/"]);
}

#[test]
fn named_path_starts_at_the_directory_of_the_file_that_names_it_or_above() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    write(
        &main_copy.join("packages/api/src/start.txt"),
        "opens '../keys/server.pem'\n",
    );
    commit_everything(&main_copy, "Open the key");
    write(&main_copy.join("packages/api/keys/server.pem"), "key\n");
    write(&main_copy.join("packages/web/keys/server.pem"), "key\n");

    let files = files_outside_git(&repository);

    assert_eq!(
        files.needed(),
        [needed_because_of_a_mention(
            "packages/api/keys/server.pem",
            "packages/api/src/start.txt"
        )]
    );
    assert_eq!(files.others(), ["packages/web/keys/server.pem"]);
}

#[test]
fn name_that_reads_like_a_word_is_not_a_mention_without_its_path() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    write(
        &main_copy.join("src/app.txt"),
        "prints its version and runs src/launcher\n",
    );
    commit_everything(&main_copy, "Run the launcher");
    write(&main_copy.join("src/launcher"), "local\n");
    write(&main_copy.join("src/version"), "7\n");

    let files = files_outside_git(&repository);

    assert_eq!(
        files.needed(),
        [needed_because_of_a_mention("src/launcher", "src/app.txt")]
    );
    assert_eq!(files.others(), ["src/version"]);
}

#[test]
fn part_of_a_longer_name_is_not_a_mention() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    write(
        &main_copy.join("src/app.txt"),
        "process.env.PORT, .env.production and old.env\n",
    );
    commit_everything(&main_copy, "Read the environment");
    write(&main_copy.join(".env"), "PORT=1\n");

    let files = files_outside_git(&repository);

    assert!(files.needed().is_empty(), "{:?}", files.needed());
    assert_eq!(files.others(), [".env"]);
}

#[test]
fn name_shared_with_a_file_in_git_is_not_a_mention() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    write(&main_copy.join("guide/index.txt"), "see app.txt\n");
    commit_everything(&main_copy, "Describe the application");
    write(&main_copy.join("guide/app.txt"), "experiment\n");

    let files = files_outside_git(&repository);

    assert!(files.needed().is_empty(), "{:?}", files.needed());
    assert_eq!(files.others(), ["guide/app.txt"]);
}

#[test]
fn leftovers_of_tools_and_empty_directories_are_not_shown() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    write(&main_copy.join("build/in-git.txt"), "kept\n");
    commit_everything(&main_copy, "Keep a directory named build");
    for leftover in [
        ".DS_Store",
        ".idea/workspace.xml",
        "dist/app.js",
        "node_modules/package/index.js",
        "sandbox/target/debug/app",
        "src/.app.txt.swp",
        "web/node_modules/package/index.js",
    ] {
        write(&main_copy.join(leftover), "leftover\n");
    }
    fs::create_dir_all(main_copy.join("empty/directory")).unwrap();
    write(&main_copy.join("sandbox/notes.txt"), "private\n");
    write(&main_copy.join("build/local.txt"), "private\n");

    let files = files_outside_git(&repository);

    assert!(files.needed().is_empty(), "{:?}", files.needed());
    assert_eq!(files.others(), ["build/local.txt", "sandbox/notes.txt"]);
    assert_eq!(
        files.places_of_the_others(),
        ["build/local.txt", "sandbox/"]
    );
}

#[test]
fn directory_is_a_place_of_the_others_only_when_it_holds_a_file_that_is_not_needed() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    write(
        &main_copy.join("src/app.txt"),
        "reads only-needed/token.txt and mixed/licence.txt\n",
    );
    commit_everything(&main_copy, "Read the tokens");
    write(&main_copy.join("only-needed/token.txt"), "one\n");
    write(&main_copy.join("mixed/licence.txt"), "two\n");
    write(&main_copy.join("mixed/draft.txt"), "three\n");

    let files = files_outside_git(&repository);

    assert_eq!(
        files.needed(),
        [
            needed_because_of_a_mention("mixed/licence.txt", "src/app.txt"),
            needed_because_of_a_mention("only-needed/token.txt", "src/app.txt"),
        ]
    );
    assert_eq!(files.others(), ["mixed/draft.txt"]);
    assert_eq!(files.places_of_the_others(), ["mixed/"]);
}

#[test]
fn repository_inside_the_main_copy_is_named_without_its_files() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    write(&main_copy.join("src/app.txt"), "uses library\n");
    commit_everything(&main_copy, "Use the library");
    let library = main_copy.join("library");
    write(&library.join("code.txt"), "foreign\n");
    git(&library, &["init", "--quiet"]);

    let files = files_outside_git(&repository);

    assert!(files.needed().is_empty(), "{:?}", files.needed());
    assert_eq!(files.others(), ["library/"]);
}

#[test]
fn directory_closed_to_the_user_does_not_stop_the_search() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    let storage = main_copy.join("vendor-cache");
    write(&storage.join("rows.bin"), "rows\n");
    write(&main_copy.join("notes.txt"), "private\n");
    set_mode(&storage, 0o000);
    let is_closed = fs::read_dir(&storage).is_err();

    let files = files_outside_git(&repository);

    set_mode(&storage, 0o755);
    assert!(is_closed, "the user of the test reads closed directories");
    assert_eq!(files.others(), ["notes.txt", "vendor-cache/"]);
}

#[test]
fn values_of_the_files_are_not_among_the_findings() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    write(&main_copy.join(".env.example"), "TOKEN=\n");
    commit_everything(&main_copy, "Add the sample");
    write(&main_copy.join(".env"), "TOKEN=very-secret-value\n");
    write(&main_copy.join("server.key"), "very-secret-value\n");

    let files = files_outside_git(&repository);

    assert_eq!(
        files.needed(),
        [needed_because_of_a_sample(".env", ".env.example")]
    );
    assert_eq!(files.others(), ["server.key"]);
    assert!(!format!("{files:?}").contains("very-secret-value"));
}

#[test]
fn commit_is_read_as_it_was_made_and_not_as_the_main_copy_looks_now() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    write(&main_copy.join("Makefile"), "test:\n\tcargo test\n");
    symlink("Makefile", main_copy.join("link-to-the-makefile")).unwrap();
    let id = commit_everything(&main_copy, "Add the Makefile");
    write(&main_copy.join("Makefile"), "test:\n\tfalse\n");
    write(&main_copy.join("staged.txt"), "staged\n");
    git(&main_copy, &["add", "staged.txt"]);

    let commit = repository.copies("").checked_commit().unwrap();

    assert_eq!(commit.id(), id);
    assert_eq!(
        commit.text_of("Makefile").unwrap().as_deref(),
        Some("test:\n\tcargo test")
    );
    assert_eq!(commit.text_of("link-to-the-makefile").unwrap(), None);
    assert_eq!(commit.text_of("staged.txt").unwrap(), None);
    assert!(commit.files().contains("link-to-the-makefile"));
    assert!(!commit.files().contains("staged.txt"));
}

#[test]
fn commit_to_check_is_the_base_of_the_task_copies() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    let base = git(&main_copy, &["rev-parse", "HEAD"]);
    git(&main_copy, &["branch", "stable"]);
    write(&main_copy.join("src/app.txt"), "second version\n");
    commit_everything(&main_copy, "Continue the project");

    let commit = repository
        .copies("base = \"stable\"")
        .checked_commit()
        .unwrap();

    assert_eq!(commit.id(), base);
}

#[test]
fn copies_bring_the_named_paths_and_what_lies_below_them() {
    let copies = DemoRepository::new().copies("copy = [\".env\"]\nshare = [\"config\"]\n");

    for path in [".env", "config", "config/local.toml"] {
        assert!(copies.bring_into_a_copy(path), "{path}");
    }
    for path in [".env.local", "configuration.toml", "app/config/local.toml"] {
        assert!(!copies.bring_into_a_copy(path), "{path}");
    }
}
