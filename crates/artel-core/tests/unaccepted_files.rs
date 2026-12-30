mod data_on_disk;

use std::collections::BTreeSet;
use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use artel_core::data_directory::{AcceptedFiles, DataDirectoryError};
use artel_core::settings::SharedConfig;
use artel_core::unaccepted_files::{AffectedProjects, ShownDifference, UnacceptedFiles};
use data_on_disk::{DataOnDisk, paths_changed_since, without_hanging};

const TEMPLATE: &str = "workflows/feature.toml";
const CONFIG_OF_A_PROJECT: &str = "projects/web/config.toml";
const ONE_MEBIBYTE: usize = 1024 * 1024;
const NO_LIMIT: usize = usize::MAX;

struct AcceptedState {
    data: DataOnDisk,
    shared_config: SharedConfig,
    accepted_files: AcceptedFiles,
}

impl AcceptedState {
    fn of(files: &[(&str, &str)]) -> Self {
        let data = DataOnDisk::initialize();
        for (path, content) in files {
            data.write(path, content);
        }
        fs::create_dir(config_directory_of(&data)).unwrap();
        fs::write(shared_config_file_of(&data), "# accepted\n").unwrap();
        Self::taken_from(data)
    }

    fn taken_from(data: DataOnDisk) -> Self {
        Self {
            shared_config: SharedConfig::on_the_disk(&config_directory_of(&data)),
            accepted_files: data.accepted_files(),
            data,
        }
    }

    fn shared_config_file(&self) -> PathBuf {
        shared_config_file_of(&self.data)
    }

    fn unaccepted(&self) -> Option<UnacceptedFiles> {
        let (shared_config, accepted_files) =
            (self.shared_config.clone(), self.accepted_files.clone());
        without_hanging(move || {
            UnacceptedFiles::found_beside(&shared_config, &accepted_files).unwrap()
        })
    }

    fn found(&self) -> UnacceptedFiles {
        self.unaccepted().unwrap()
    }

    fn put_back(&self) -> Result<(), DataDirectoryError> {
        self.found().put_the_accepted_back(&self.accepted_files)
    }

    fn text(&self, path: &str) -> String {
        fs::read_to_string(self.data.path(path)).unwrap()
    }

    fn mode(&self, path: &str) -> u32 {
        mode_of(&self.data.path(path))
    }
}

fn config_directory_of(data: &DataOnDisk) -> PathBuf {
    data.data_directory.root().with_file_name("config")
}

fn shared_config_file_of(data: &DataOnDisk) -> PathBuf {
    config_directory_of(data).join("config.toml")
}

fn mode_of(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
}

fn numbered_lines(numbers: impl Iterator<Item = usize>) -> String {
    numbers.map(|number| format!("line {number}\n")).collect()
}

#[test]
fn nothing_is_found_until_a_file_changes_and_after_it_came_back() {
    let state = AcceptedState::of(&[(TEMPLATE, "accepted\n")]);

    let before_the_change = state.unaccepted();
    state.data.write(TEMPLATE, "changed\n");
    let after_the_change = state.unaccepted();
    state.data.write(TEMPLATE, "accepted\n");
    let after_the_return = state.unaccepted();

    assert!(before_the_change.is_none());
    assert_eq!(after_the_change.unwrap().names(), [TEMPLATE]);
    assert!(after_the_return.is_none());
}

#[test]
fn every_kind_of_change_is_named_in_words() {
    let state = AcceptedState::of(&[
        ("a-changed.md", "accepted\n"),
        ("b-program.sh", "true\n"),
        ("c-removed.md", "accepted\n"),
        ("d-linked.md", "accepted\n"),
    ]);
    fs::write(state.shared_config_file(), "# changed\n").unwrap();
    state.data.write("a-changed.md", "changed\n");
    fs::set_permissions(
        state.data.path("b-program.sh"),
        Permissions::from_mode(0o755),
    )
    .unwrap();
    fs::remove_file(state.data.path("c-removed.md")).unwrap();
    fs::remove_file(state.data.path("d-linked.md")).unwrap();
    symlink("nowhere", state.data.path("d-linked.md")).unwrap();
    state.data.write("e-added.md", "added\n");
    state.data.put_a_fifo_at("f-fifo");
    state.data.write("g-large.md", vec![b'#'; ONE_MEBIBYTE + 1]);

    let summaries = state.found().summaries();

    let (large, others) = summaries.split_last().unwrap();
    assert_eq!(
        others,
        [
            format!("changed {}", state.shared_config_file().display()),
            "changed a-changed.md".to_owned(),
            "changed b-program.sh: it was a file, it became a program".to_owned(),
            "removed c-removed.md".to_owned(),
            "changed d-linked.md: it was a file, it became a link to nowhere".to_owned(),
            "added e-added.md".to_owned(),
            "added f-fifo: it is not readable (it is not a regular file)".to_owned(),
        ]
    );
    assert!(
        large.starts_with("added g-large.md: it is a file larger than 1 MiB with sha256 "),
        "{large}"
    );
}

#[test]
fn difference_shows_three_lines_around_every_change() {
    let state = AcceptedState::of(&[(TEMPLATE, &numbered_lines(1..=20))]);
    let changed = numbered_lines(1..=20)
        .replace("line 5\n", "changed 5\n")
        .replace("line 15\n", "")
        .replace("line 16\n", "line 16\nadded\n");
    state.data.write(TEMPLATE, changed);

    let difference = state.found().difference(NO_LIMIT);

    assert!(difference.is_whole());
    assert_eq!(
        difference.lines,
        [
            TEMPLATE,
            "@@ -2,7 +2,7 @@",
            " line 2",
            " line 3",
            " line 4",
            "-line 5",
            "+changed 5",
            " line 6",
            " line 7",
            " line 8",
            "@@ -12,8 +12,8 @@",
            " line 12",
            " line 13",
            " line 14",
            "-line 15",
            " line 16",
            "+added",
            " line 17",
            " line 18",
            " line 19",
        ]
    );
}

#[test]
fn added_and_removed_files_are_shown_whole_with_their_missing_last_line_feed() {
    let state = AcceptedState::of(&[("removed.md", "first\nsecond")]);
    fs::remove_file(state.data.path("removed.md")).unwrap();
    state.data.write(TEMPLATE, "added\n");

    assert_eq!(
        state.found().difference(NO_LIMIT).lines,
        [
            "removed.md",
            "@@ -1,2 +0,0 @@",
            "-first",
            "-second [no line feed at the end of the file]",
            TEMPLATE,
            "@@ -0,0 +1,1 @@",
            "+added",
        ]
    );
}

#[test]
fn long_difference_is_cut_and_the_lines_left_out_are_counted() {
    let state = AcceptedState::of(&[]);
    state.data.write("a.md", numbered_lines(1..=10));
    state.data.write("b.md", "added\n");

    let difference = state.found().difference(5);

    assert_eq!(
        difference,
        ShownDifference {
            lines: ["a.md", "@@ -0,0 +1,10 @@", "+line 1", "+line 2", "+line 3"]
                .map(str::to_owned)
                .to_vec(),
            lines_left_out: 10,
            has_a_cut_line: false,
            leaves_out_a_large_file: false,
        }
    );
    assert!(!difference.is_whole());
}

#[test]
fn long_line_is_cut_between_its_characters() {
    let state = AcceptedState::of(&[]);
    state
        .data
        .write(TEMPLATE, format!("#{}\n", "я".repeat(600)));

    let difference = state.found().difference(NO_LIMIT);

    assert_eq!(
        difference.lines.last().unwrap(),
        &format!("+#{} [202 more bytes]", "я".repeat(499))
    );
    assert!(difference.has_a_cut_line);
    assert!(!difference.is_whole());
}

#[test]
fn nothing_in_a_name_or_a_text_reaches_the_terminal_as_a_code() {
    let state = AcceptedState::of(&[]);
    state.data.write(
        "notes\u{1b}[2J.md",
        b"\x1b[31mred\r\nturned \xe2\x80\xae back\n\xff\n",
    );

    let found = state.found();

    assert_eq!(found.summaries(), ["added notes\\u{1b}[2J.md"]);
    assert_eq!(
        found.difference(NO_LIMIT).lines,
        [
            "notes\\u{1b}[2J.md",
            "@@ -0,0 +1,3 @@",
            "+\\u{1b}[31mred\\r",
            "+turned \\u{202e} back",
            "+\\xff",
        ]
    );
}

#[test]
fn texts_too_long_to_compare_are_shown_as_removed_and_added() {
    let state = AcceptedState::of(&[(TEMPLATE, &numbered_lines(1..=3000))]);
    state.data.write(TEMPLATE, numbered_lines((1..=3000).rev()));

    let difference = state.found().difference(NO_LIMIT);

    assert_eq!(difference.lines[1], "@@ -1,3000 +1,3000 @@");
    assert_eq!(difference.lines.len(), 6002);
}

#[test]
fn file_too_large_to_compare_is_left_out_of_the_difference() {
    let large = "#".repeat(ONE_MEBIBYTE + 1);
    let state = AcceptedState::of(&[("becomes-large.md", "accepted\n"), ("was-large.md", &large)]);
    state.data.write("becomes-large.md", &large);
    state.data.write("was-large.md", "changed\n");

    let difference = state.found().difference(100);

    assert_eq!(
        difference,
        ShownDifference {
            lines: Vec::new(),
            lines_left_out: 0,
            has_a_cut_line: false,
            leaves_out_a_large_file: true,
        }
    );
    assert!(!difference.is_whole());
}

#[test]
fn item_follows_the_content_of_the_changes() {
    let state = AcceptedState::of(&[(TEMPLATE, "accepted\n")]);
    let item_with = |content: &str| {
        state.data.write(TEMPLATE, content);
        state.found().item()
    };

    let first = item_with("first\n");
    let second = item_with("second\n");
    let first_again = item_with("first\n");
    state.data.write("notes.md", "added\n");
    let with_another_file = state.found().item();

    assert_eq!(first, first_again);
    assert_eq!(BTreeSet::from([first, second, with_another_file]).len(), 3);
    assert!(first < 1 << 53);
}

#[test]
fn file_of_a_project_affects_that_project_and_any_other_file_affects_every_project() {
    let state = AcceptedState::of(&[]);
    state.data.write(CONFIG_OF_A_PROJECT, "added\n");
    let after_the_config_of_a_project = state.found().affected_projects();
    state.data.write("projects/api/notes/a.md", "added\n");
    let after_a_file_of_another_project = state.found().affected_projects();
    state.data.write(TEMPLATE, "added\n");
    let after_the_template = state.found().affected_projects();

    let only = |projects: &[&str]| {
        AffectedProjects::Only(projects.iter().map(|&project| project.to_owned()).collect())
    };
    assert_eq!(after_the_config_of_a_project, only(&["web"]));
    assert_eq!(after_a_file_of_another_project, only(&["api", "web"]));
    assert_eq!(after_the_template, AffectedProjects::Every);
}

#[test]
fn shared_config_affects_every_project() {
    let state = AcceptedState::of(&[]);
    let before_the_change = state.unaccepted();
    fs::write(state.shared_config_file(), "# changed\n").unwrap();

    let found = state.found();

    assert!(before_the_change.is_none());
    assert!(found.change_the_shared_config());
    assert_eq!(found.affected_projects(), AffectedProjects::Every);
}

#[test]
fn trees_give_the_whole_difference_to_git() {
    let state = AcceptedState::of(&[(TEMPLATE, "accepted\n")]);
    fs::write(state.shared_config_file(), "# changed\n").unwrap();
    state.data.write(TEMPLATE, "changed\n");
    state.data.write("notes.md", "added\n");

    let [accepted, found] = state
        .found()
        .trees_to_compare(&state.accepted_files)
        .unwrap();

    assert_eq!(
        state
            .data
            .git(&["diff", "--name-status", &accepted, &found]),
        "A\tnotes.md\nM\trun/shared-config.toml\nM\tworkflows/feature.toml"
    );
}

#[test]
fn everything_on_the_disk_is_added_whole_when_nobody_recorded_what_was_accepted() {
    let committed = AcceptedState::of(&[(TEMPLATE, "committed\n")]);
    let state = AcceptedState {
        shared_config: committed.shared_config.before_it_appeared(),
        accepted_files: AcceptedFiles::not_recorded(&committed.data.data_directory),
        data: committed.data,
    };

    let found = state.found();
    let [accepted_tree, found_tree] = found.trees_to_compare(&state.accepted_files).unwrap();

    assert_eq!(
        found.summaries(),
        [
            format!("added {}", state.shared_config_file().display()),
            "added .gitignore".to_owned(),
            format!("added {TEMPLATE}"),
        ]
    );
    assert_eq!(found.affected_projects(), AffectedProjects::Every);
    assert_eq!(state.data.git(&["ls-tree", "-r", &accepted_tree]), "");
    assert_eq!(
        state
            .data
            .git(&["diff", "--name-status", &accepted_tree, &found_tree]),
        "A\t.gitignore\nA\trun/shared-config.toml\nA\tworkflows/feature.toml"
    );
}

#[test]
fn files_nobody_recorded_wait_for_an_answer_even_when_they_are_removed() {
    let state = AcceptedState::of(&[]);
    fs::remove_file(state.shared_config_file()).unwrap();
    fs::remove_file(state.data.path(".gitignore")).unwrap();

    let found = UnacceptedFiles::found_beside(
        &state.shared_config.before_it_appeared(),
        &AcceptedFiles::not_recorded(&state.data.data_directory),
    )
    .unwrap()
    .unwrap();

    assert_eq!(found.summaries(), Vec::<String>::new());
}

#[test]
fn rejected_change_is_kept_under_a_reference_beside_the_branch() {
    let state = AcceptedState::of(&[(TEMPLATE, "accepted\n"), ("removed.md", "accepted\n")]);
    fs::write(state.shared_config_file(), "# changed\n").unwrap();
    state.data.write(TEMPLATE, "changed\n");
    fs::remove_file(state.data.path("removed.md")).unwrap();
    let status_before = state.data.git(&["status", "--porcelain"]);

    let found = state.found();
    let reference = found.save_as_rejected(&state.accepted_files).unwrap();

    assert_eq!(reference, format!("refs/artel/rejected/{}", found.item()));
    assert_eq!(
        state
            .data
            .git(&["show", "--format=", "--name-status", &reference]),
        "D\tremoved.md\nM\trun/shared-config.toml\nM\tworkflows/feature.toml"
    );
    assert_eq!(
        state
            .data
            .git(&["show", &format!("{reference}:{TEMPLATE}")]),
        "changed"
    );
    assert_eq!(
        state
            .data
            .git(&["show", &format!("{reference}:run/shared-config.toml")]),
        "# changed"
    );
    assert_eq!(
        state.data.git(&["rev-parse", "main"]),
        state.accepted_files.revision().unwrap().commit()
    );
    assert_eq!(state.data.git(&["status", "--porcelain"]), status_before);
}

#[test]
fn changed_removed_and_added_files_are_put_back() {
    let state = AcceptedState::of(&[
        (TEMPLATE, "accepted\n"),
        (CONFIG_OF_A_PROJECT, "accepted\n"),
    ]);
    fs::write(state.shared_config_file(), "# changed\n").unwrap();
    state.data.write(TEMPLATE, "changed\n");
    fs::remove_dir_all(state.data.path("projects")).unwrap();
    state.data.write("notes/added.md", "added\n");
    state.data.put_a_fifo_at("notes/fifo");

    state.put_back().unwrap();

    assert!(state.unaccepted().is_none());
    assert_eq!(state.text(TEMPLATE), "accepted\n");
    assert_eq!(state.text(CONFIG_OF_A_PROJECT), "accepted\n");
    assert_eq!(
        fs::read_to_string(state.shared_config_file()).unwrap(),
        "# accepted\n"
    );
    assert!(!state.data.path("notes/added.md").exists());
}

#[test]
fn file_put_back_keeps_its_permissions_and_is_a_program_only_if_it_was_accepted_as_one() {
    let data = DataOnDisk::initialize();
    fs::create_dir(config_directory_of(&data)).unwrap();
    for (path, mode) in [("secret", 0o600), ("text", 0o644), ("program", 0o755)] {
        data.write(path, "accepted\n");
        fs::set_permissions(data.path(path), Permissions::from_mode(mode)).unwrap();
    }
    let state = AcceptedState::taken_from(data);
    for path in ["secret", "text", "program"] {
        state.data.write(path, "changed\n");
    }
    fs::set_permissions(state.data.path("text"), Permissions::from_mode(0o755)).unwrap();
    fs::set_permissions(state.data.path("program"), Permissions::from_mode(0o644)).unwrap();

    state.put_back().unwrap();

    assert!(state.unaccepted().is_none());
    assert_eq!(
        ["secret", "text", "program"].map(|path| state.mode(path)),
        [0o600, 0o644, 0o755]
    );
}

#[test]
fn file_takes_the_place_of_the_link_and_the_file_behind_the_link_is_left_alone() {
    let state = AcceptedState::of(&[(TEMPLATE, "accepted\n")]);
    let behind_the_link = state.data.data_directory.root().with_file_name("outside");
    fs::write(&behind_the_link, "outside\n").unwrap();
    fs::remove_file(state.data.path(TEMPLATE)).unwrap();
    symlink(&behind_the_link, state.data.path(TEMPLATE)).unwrap();

    state.put_back().unwrap();

    assert!(state.unaccepted().is_none());
    assert!(!state.data.path(TEMPLATE).is_symlink());
    assert_eq!(state.text(TEMPLATE), "accepted\n");
    assert_eq!(fs::read_to_string(&behind_the_link).unwrap(), "outside\n");
}

#[test]
fn accepted_link_to_a_directory_is_put_back_as_a_link() {
    let data = DataOnDisk::initialize();
    fs::create_dir(config_directory_of(&data)).unwrap();
    symlink("nowhere", data.path("shared")).unwrap();
    let state = AcceptedState::taken_from(data);
    fs::remove_file(state.data.path("shared")).unwrap();
    state.data.write("shared/added.md", "added\n");

    state.put_back().unwrap();

    assert!(state.unaccepted().is_none());
    assert_eq!(
        fs::read_link(state.data.path("shared")).unwrap(),
        Path::new("nowhere")
    );
}

#[test]
fn directory_in_place_of_a_file_and_a_file_in_place_of_a_directory_give_way() {
    let state = AcceptedState::of(&[(TEMPLATE, "accepted\n"), ("notes", "accepted\n")]);
    fs::remove_dir_all(state.data.path("workflows")).unwrap();
    state.data.write("workflows", "a file\n");
    fs::remove_file(state.data.path("notes")).unwrap();
    state.data.write("notes/deep/added.md", "added\n");

    state.put_back().unwrap();

    assert!(state.unaccepted().is_none());
    assert_eq!(state.text(TEMPLATE), "accepted\n");
    assert_eq!(state.text("notes"), "accepted\n");
}

#[test]
fn directory_with_a_file_arteld_does_not_keep_is_not_removed() {
    let state = AcceptedState::of(&[(".gitignore", "*.draft\n"), ("notes", "accepted\n")]);
    fs::remove_file(state.data.path("notes")).unwrap();
    state
        .data
        .write("notes/mine.draft", "never seen by arteld\n");
    let refusal = state.put_back().unwrap_err().to_string();

    assert!(
        refusal.contains(state.data.path("notes").to_str().unwrap()),
        "{refusal}"
    );
    assert_eq!(state.text("notes/mine.draft"), "never seen by arteld\n");
    assert_eq!(paths_changed_since(&state.accepted_files), ["notes"]);
}

#[test]
fn large_file_is_put_back_from_git_only_with_its_accepted_content() {
    let data = DataOnDisk::initialize();
    fs::create_dir(config_directory_of(&data)).unwrap();
    let content = vec![b'#'; ONE_MEBIBYTE + 1];
    data.write("large.md", &content);
    let state = AcceptedState::taken_from(data);
    let object = state.data.git(&["rev-parse", "HEAD:large.md"]);
    state.data.write("large.md", "changed\n");
    let object_of_the_change = state.data.git(&["hash-object", "-w", "large.md"]);

    state.data.git(&["replace", &object, &object_of_the_change]);
    let refusal = state.put_back().unwrap_err().to_string();
    let after_the_refusal = state.text("large.md");
    state.data.git(&["replace", "--delete", &object]);
    state.put_back().unwrap();

    assert_eq!(
        refusal,
        format!(
            "the content of {} kept in git is not the accepted one",
            state.data.path("large.md").display()
        )
    );
    assert_eq!(after_the_refusal, "changed\n");
    assert!(state.unaccepted().is_none());
    assert_eq!(fs::read(state.data.path("large.md")).unwrap(), content);
}

#[test]
fn what_was_never_read_cannot_be_put_back() {
    let data = DataOnDisk::initialize();
    fs::create_dir(config_directory_of(&data)).unwrap();
    data.put_a_fifo_at("notes");
    let state = AcceptedState::taken_from(data);
    fs::remove_file(state.data.path("notes")).unwrap();

    let refusal = state
        .found()
        .refuse_what_cannot_be_put_back(&state.data.data_directory)
        .unwrap_err();

    assert_eq!(
        refusal.to_string(),
        format!(
            "{} was not readable when it was accepted, so there is nothing to put back",
            state.data.path("notes").display()
        )
    );
}

#[test]
fn closed_directory_is_named_before_anything_is_put_back() {
    let state = AcceptedState::of(&[(TEMPLATE, "accepted\n")]);
    let workflows = state.data.path("workflows");
    fs::set_permissions(&workflows, Permissions::from_mode(0o000)).unwrap();
    let root_lists_every_directory = fs::read_dir(&workflows).is_ok();
    let refusal = state.unaccepted().map(|found| {
        found
            .refuse_what_cannot_be_put_back(&state.data.data_directory)
            .unwrap_err()
            .to_string()
    });
    fs::set_permissions(&workflows, Permissions::from_mode(0o755)).unwrap();

    if root_lists_every_directory {
        assert_eq!(refusal, None);
        return;
    }
    assert_eq!(
        refusal.unwrap(),
        format!(
            "arteld cannot look into the directory {}: \
             make it readable, then look at `artel attention list` again",
            workflows.display()
        )
    );
}
