mod data_on_disk;

use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixListener;

use artel_core::data_directory::AcceptedFiles;
use artel_core::settings::{SharedConfig, SharedSettings};
use data_on_disk::{DataOnDisk, make_fifo, paths_changed_since, without_hanging};

const TEMPLATE: &str = "workflows/feature.toml";
const ONE_MEBIBYTE: usize = 1024 * 1024;

fn text_in(accepted_files: &AcceptedFiles, data: &DataOnDisk, path: &str) -> Option<String> {
    accepted_files
        .text_of(&data.path(path))
        .unwrap()
        .map(str::to_owned)
}

fn refusal_to_read(accepted_files: &AcceptedFiles, data: &DataOnDisk, path: &str) -> String {
    accepted_files
        .text_of(&data.path(path))
        .unwrap_err()
        .to_string()
}

#[test]
fn text_changed_on_the_disk_is_not_read_until_the_change_is_accepted() {
    let data = DataOnDisk::initialize();
    data.write(TEMPLATE, "accepted");
    let mut accepted_files = data.accepted_files();

    data.write(TEMPLATE, "changed");
    let before_the_change_is_accepted = text_in(&accepted_files, &data, TEMPLATE);
    let found_files = accepted_files.found_on_the_disk().unwrap();
    accepted_files.accept(found_files).unwrap();

    assert_eq!(before_the_change_is_accepted.as_deref(), Some("accepted"));
    assert_eq!(
        text_in(&accepted_files, &data, TEMPLATE).as_deref(),
        Some("changed")
    );
    assert!(paths_changed_since(&accepted_files).is_empty());
}

#[test]
fn added_changed_and_removed_files_are_named_in_the_order_of_their_paths() {
    let data = DataOnDisk::initialize();
    data.write("projects/demo/config.toml", "");
    data.write(TEMPLATE, "accepted");
    data.write("workflows/untouched.toml", "accepted");
    let accepted_files = data.accepted_files();

    data.write("notes/new.md", "added");
    data.write(TEMPLATE, "modified");
    fs::remove_file(data.path("projects/demo/config.toml")).unwrap();

    assert_eq!(
        paths_changed_since(&accepted_files),
        ["notes/new.md", "projects/demo/config.toml", TEMPLATE]
    );
}

#[test]
fn file_that_became_a_program_is_a_change() {
    let data = DataOnDisk::initialize();
    data.write("scripts/dump.sh", "true\n");
    let accepted_files = data.accepted_files();

    fs::set_permissions(data.path("scripts/dump.sh"), Permissions::from_mode(0o755)).unwrap();

    assert_eq!(paths_changed_since(&accepted_files), ["scripts/dump.sh"]);
}

#[test]
fn directories_with_the_work_of_arteld_are_left_out() {
    let data = DataOnDisk::initialize();
    data.write("projects/demo/config.toml", "");
    fs::remove_file(data.path(".gitignore")).unwrap();
    let accepted_files = data.accepted_files();

    for path in [
        ".git/description",
        "run/operator.sock",
        "projects/demo/journal/2026-12-29.jsonl",
        "projects/demo/bodies/2026-12-29/1.txt",
        "projects/demo/worktrees/demo-1/README.md",
        "workflows/.git/HEAD",
    ] {
        data.write(path, "written by arteld or by git");
    }
    let after_the_work_of_arteld = paths_changed_since(&accepted_files);
    for path in ["journal/notes.md", "workflows/run/check.toml"] {
        data.write(path, "written by somebody");
    }

    assert!(after_the_work_of_arteld.is_empty());
    assert_eq!(
        paths_changed_since(&accepted_files),
        ["journal/notes.md", "workflows/run/check.toml"]
    );
}

#[test]
fn new_file_excluded_by_the_git_rules_is_neither_a_change_nor_a_setting() {
    let data = DataOnDisk::initialize();
    data.write(".gitignore", ".DS_Store\n/scratch/\n");
    let accepted_files = data.accepted_files();

    data.write(".DS_Store", "finder");
    data.write("workflows/.DS_Store", "finder");
    data.write("scratch/feature.toml", "draft");
    let after_the_excluded_files = paths_changed_since(&accepted_files);
    let accepted_again = data.accepted_files();
    data.write(TEMPLATE, "added");

    assert!(after_the_excluded_files.is_empty());
    assert_eq!(text_in(&accepted_again, &data, ".DS_Store"), None);
    assert_eq!(
        text_in(&accepted_again, &data, "scratch/feature.toml"),
        None
    );
    assert_eq!(paths_changed_since(&accepted_files), [TEMPLATE]);
}

#[test]
fn accepted_file_cannot_be_excluded_afterwards() {
    let data = DataOnDisk::initialize();
    data.write(TEMPLATE, "accepted");
    let accepted_files = data.accepted_files();

    data.write(".git/info/exclude", "feature.toml\n");
    data.write(TEMPLATE, "changed");
    let accepted_after_a_restart = data.accepted_files();

    assert_eq!(paths_changed_since(&accepted_files), [TEMPLATE]);
    assert_eq!(
        text_in(&accepted_after_a_restart, &data, TEMPLATE).as_deref(),
        Some("changed")
    );
}

#[test]
fn accepted_files_are_compared_without_git() {
    let data = DataOnDisk::initialize();
    data.write(TEMPLATE, "accepted");
    let accepted_files = data.accepted_files();

    fs::remove_dir_all(data.path(".git")).unwrap();
    let before_the_change = paths_changed_since(&accepted_files);
    data.write(TEMPLATE, "changed");

    assert!(before_the_change.is_empty());
    assert_eq!(paths_changed_since(&accepted_files), [TEMPLATE]);
}

#[test]
fn fifo_and_socket_are_seen_as_changes_but_are_not_opened() {
    let data = DataOnDisk::initialize();
    data.write(TEMPLATE, "accepted");
    let accepted_files = data.accepted_files();

    fs::remove_file(data.path(TEMPLATE)).unwrap();
    data.put_a_fifo_at(TEMPLATE);
    let _listener = UnixListener::bind(data.path("workflows/socket")).unwrap();
    let changed_paths = paths_changed_since(&accepted_files);
    let accepted_with_the_fifo = data.accepted_files();

    assert_eq!(changed_paths, [TEMPLATE, "workflows/socket"]);
    assert_eq!(
        refusal_to_read(&accepted_with_the_fifo, &data, TEMPLATE),
        "it is not a regular file"
    );
    assert!(paths_changed_since(&accepted_with_the_fifo).is_empty());
}

#[test]
fn fifo_in_place_of_the_git_rules_hides_nothing_and_does_not_hang_the_look() {
    for path_of_the_rules in [".gitignore", "workflows/.gitignore", ".git/info/exclude"] {
        let data = DataOnDisk::initialize();
        data.write("workflows/untouched.toml", "accepted");
        let accepted_files = data.accepted_files();

        let _the_rules_may_be_absent = fs::remove_file(data.path(path_of_the_rules));
        data.put_a_fifo_at(path_of_the_rules);
        data.write(TEMPLATE, "added");

        let changed_paths = paths_changed_since(&accepted_files);
        assert!(
            changed_paths.contains(&TEMPLATE.to_owned()),
            "{path_of_the_rules}: {changed_paths:?}"
        );
    }
}

#[test]
fn link_to_a_file_is_read_through() {
    let data = DataOnDisk::initialize();
    let file_behind_the_link = data.data_directory.root().with_file_name("feature.toml");
    fs::write(&file_behind_the_link, "accepted").unwrap();
    fs::create_dir(data.path("workflows")).unwrap();
    symlink(&file_behind_the_link, data.path(TEMPLATE)).unwrap();
    let accepted_files = data.accepted_files();

    fs::write(&file_behind_the_link, "changed").unwrap();

    assert_eq!(
        text_in(&accepted_files, &data, TEMPLATE).as_deref(),
        Some("accepted")
    );
    assert_eq!(paths_changed_since(&accepted_files), [TEMPLATE]);
}

#[test]
fn link_to_a_directory_is_one_entry_and_the_settings_behind_it_are_refused() {
    let data = DataOnDisk::initialize();
    let directory_behind_the_link = data.data_directory.root().with_file_name("shared");
    fs::create_dir(&directory_behind_the_link).unwrap();
    fs::write(directory_behind_the_link.join("feature.toml"), "text").unwrap();
    let accepted_files = data.accepted_files();

    symlink(&directory_behind_the_link, data.path("workflows")).unwrap();
    let changed_paths = paths_changed_since(&accepted_files);
    let accepted_with_the_link = data.accepted_files();
    fs::write(directory_behind_the_link.join("feature.toml"), "changed").unwrap();

    let explanation = format!(
        "{} is a link to {}, and settings are not read through a link to a directory",
        data.path("workflows").display(),
        directory_behind_the_link.display()
    );
    assert_eq!(changed_paths, ["workflows"]);
    assert_eq!(
        refusal_to_read(&accepted_with_the_link, &data, TEMPLATE),
        explanation
    );
    assert_eq!(
        accepted_with_the_link
            .names_in(&data.path("workflows"))
            .unwrap_err()
            .to_string(),
        explanation
    );
    assert!(paths_changed_since(&accepted_with_the_link).is_empty());
}

#[test]
fn link_that_leads_nowhere_is_a_change_and_not_a_setting() {
    let data = DataOnDisk::initialize();
    let accepted_files = data.accepted_files();

    fs::create_dir(data.path("workflows")).unwrap();
    symlink("nowhere", data.path(TEMPLATE)).unwrap();
    let changed_paths = paths_changed_since(&accepted_files);

    assert_eq!(changed_paths, [TEMPLATE]);
    assert_eq!(
        refusal_to_read(&data.accepted_files(), &data, TEMPLATE),
        "it is a link to nowhere, which is not a file"
    );
}

#[test]
fn file_larger_than_one_mebibyte_is_compared_but_is_not_a_setting() {
    let data = DataOnDisk::initialize();
    let mut content = vec![b'#'; ONE_MEBIBYTE];
    data.write("workflows/largest.toml", &content);
    content.push(b'#');
    data.write(TEMPLATE, &content);
    let accepted_files = data.accepted_files();

    let before_the_change = paths_changed_since(&accepted_files);
    content[ONE_MEBIBYTE] = b'!';
    data.write(TEMPLATE, &content);

    assert!(before_the_change.is_empty());
    assert_eq!(paths_changed_since(&accepted_files), [TEMPLATE]);
    assert_eq!(
        text_in(&accepted_files, &data, "workflows/largest.toml").map(|text| text.len()),
        Some(ONE_MEBIBYTE)
    );
    assert_eq!(
        refusal_to_read(&accepted_files, &data, TEMPLATE),
        "it is larger than 1 MiB, and settings are read only from smaller files"
    );
}

#[test]
fn directory_that_cannot_be_listed_is_one_entry_and_its_settings_are_refused() {
    let data = DataOnDisk::initialize();
    data.write(TEMPLATE, "accepted");
    let accepted_files = data.accepted_files();

    let workflows = data.path("workflows");
    fs::set_permissions(&workflows, Permissions::from_mode(0o000)).unwrap();
    let root_lists_every_directory = fs::read_dir(&workflows).is_ok();
    let changed_paths = paths_changed_since(&accepted_files);
    let accepted_without_the_directory = data.accepted_files();
    fs::set_permissions(&workflows, Permissions::from_mode(0o755)).unwrap();

    if root_lists_every_directory {
        assert!(changed_paths.is_empty());
        return;
    }
    assert_eq!(changed_paths, ["workflows", TEMPLATE]);
    assert_eq!(
        refusal_to_read(&accepted_without_the_directory, &data, TEMPLATE),
        format!("{}: Permission denied (os error 13)", workflows.display())
    );
}

#[test]
fn directory_replaced_with_a_file_is_named_in_the_refusal() {
    let data = DataOnDisk::initialize();
    data.write("workflows", "a file");
    let accepted_files = data.accepted_files();

    assert_eq!(
        refusal_to_read(&accepted_files, &data, TEMPLATE),
        format!("{} is not a directory", data.path("workflows").display())
    );
}

#[cfg(target_os = "macos")]
#[test]
fn file_name_is_found_however_its_letters_are_composed() {
    let data = DataOnDisk::initialize();
    let composed = "workflows/новы\u{439}.toml";
    let as_saved_by_the_editor = "workflows/новы\u{438}\u{306}.toml";
    data.write(as_saved_by_the_editor, "accepted");
    let accepted_files = data.accepted_files();

    assert_eq!(
        text_in(&accepted_files, &data, composed).as_deref(),
        Some("accepted")
    );
    assert_eq!(
        text_in(&accepted_files, &data, as_saved_by_the_editor).as_deref(),
        Some("accepted")
    );
    assert!(paths_changed_since(&accepted_files).is_empty());
}

#[test]
fn shared_config_keeps_its_accepted_text_and_a_change_of_the_file_is_seen() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("config.toml");
    let absent = SharedConfig::on_the_disk(directory.path());
    fs::write(&file, "data_dir = \"/accepted\"\n").unwrap();
    let accepted = SharedConfig::on_the_disk(directory.path());

    fs::write(&file, "data_dir = \"/changed\"\n").unwrap();
    let found = SharedConfig::on_the_disk(directory.path());

    assert_eq!(absent.text().unwrap(), None);
    assert_ne!(absent, accepted);
    assert_ne!(accepted, found);
    assert_eq!(accepted.text().unwrap(), Some("data_dir = \"/accepted\"\n"));
}

#[test]
fn shared_config_that_is_a_fifo_is_refused_and_does_not_hang_the_reader() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("config.toml");
    make_fifo(&file);

    let config_directory = directory.path().to_owned();
    let refusal = without_hanging(move || {
        SharedSettings::load(&config_directory, &config_directory).unwrap_err()
    });

    assert_eq!(
        refusal.to_string(),
        format!("settings path {}: it is not a regular file", file.display())
    );
}

#[test]
fn new_data_directory_holds_only_what_arteld_wrote_itself_until_a_file_is_added_or_changed() {
    let holds_only_the_written_by_arteld = |data: &DataOnDisk| {
        AcceptedFiles::not_recorded(&data.data_directory)
            .found_on_the_disk()
            .unwrap()
            .are_only_what_arteld_wrote_itself()
    };
    let untouched = DataOnDisk::initialize();
    let with_a_journal = DataOnDisk::initialize();
    with_a_journal.write("projects/web/journal/2026-12-30.jsonl", "{}\n");
    let with_a_template = DataOnDisk::initialize();
    with_a_template.write("workflows/feature.toml", "name = \"feature\"\n");
    let with_other_rules = DataOnDisk::initialize();
    with_other_rules.write(".gitignore", "/run/\n/workflows/\n");
    let without_the_rules = DataOnDisk::initialize();
    fs::remove_file(without_the_rules.path(".gitignore")).unwrap();

    assert!(holds_only_the_written_by_arteld(&untouched));
    assert!(holds_only_the_written_by_arteld(&with_a_journal));
    assert!(!holds_only_the_written_by_arteld(&with_a_template));
    assert!(!holds_only_the_written_by_arteld(&with_other_rules));
    assert!(!holds_only_the_written_by_arteld(&without_the_rules));
}
