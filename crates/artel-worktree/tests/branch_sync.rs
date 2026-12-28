mod demo_repository;

use std::cell::Cell;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use artel_worktree::{
    BranchLag, BranchSync, Checkpoint, CopyError, ScriptWatch, SyncMethod, SyncOutcome, TaskCopy,
    UndoneSync,
};
use demo_repository::{
    DemoRepository, NeverStopped, commit_everything, git, read, stop_git_on_a_conflict, write,
};
use rustix::process::{Pid, Signal, kill_process_group};

const TASK: u64 = 7;
const BRANCH: &str = "task/7-fix-login";
const MAIN: &str = "refs/heads/main";
const AFTER_EVENT: u64 = 41;
const OWN_PROCESS_GROUP: i32 = 0;
const BOTH_METHODS: [SyncMethod; 2] = [SyncMethod::Rebase, SyncMethod::Merge];

const HOOKS_OF_A_SYNC: [&str; 9] = [
    "commit-msg",
    "post-checkout",
    "post-commit",
    "post-merge",
    "post-rewrite",
    "pre-commit",
    "pre-merge-commit",
    "pre-rebase",
    "prepare-commit-msg",
];

const SIGNING_PROGRAM: &str = "#!/bin/sh
cat > /dev/null
echo '[GNUPG:] SIG_CREATED ' >&2
echo '-----BEGIN PGP SIGNATURE-----'
echo 'signed by the demo program'
echo '-----END PGP SIGNATURE-----'
";
const REFUSING_PROGRAM: &str = "#!/bin/sh
echo 'the key is locked' >&2
exit 1
";
const HANGING_PROGRAM: &str = "#!/bin/sh
touch \"$(dirname \"$0\")/signing\"
sleep 600
";

struct BranchBehindMain {
    repository: DemoRepository,
    copy: TaskCopy,
    base: String,
}

impl BranchBehindMain {
    fn new() -> Self {
        let repository = DemoRepository::new();
        let copy = repository.copies("").create(TASK, "Fix login").unwrap();
        let base = copy.head_commit().unwrap();
        Self {
            repository,
            copy,
            base,
        }
    }

    fn with_one_commit_on_each_side() -> Self {
        let task = Self::new();
        task.commit_in_the_copy("src/feature.txt", "feature\n", "Add the feature");
        task.commit_in_main("src/other.txt", "other\n", "Add the other file");
        task
    }

    fn with_a_conflict() -> Self {
        let task = Self::new();
        task.commit_in_the_copy("src/feature.txt", "feature\n", "Add the feature");
        task.commit_in_the_copy("src/app.txt", "ours\n", "Rewrite the app");
        task.commit_in_main("src/app.txt", "theirs\n", "Rewrite the app differently");
        task
    }

    fn directory(&self) -> &Path {
        self.copy.directory()
    }

    fn git(&self, arguments: &[&str]) -> String {
        git(self.directory(), arguments)
    }

    fn set(&self, setting: &str, value: &str) {
        git(&self.repository.main_copy(), &["config", setting, value]);
    }

    fn sign_commits_with(&self, program: &str) {
        let file = self.repository.root().join("signing-program");
        write_program(&file, program);
        self.set("commit.gpgSign", "true");
        self.set("gpg.program", file.to_str().unwrap());
    }

    fn commit_in_the_copy(&self, file: &str, contents: &str, message: &str) -> String {
        write(&self.directory().join(file), contents);
        commit_everything(self.directory(), message)
    }

    fn commit_in_main(&self, file: &str, contents: &str, message: &str) -> String {
        let main_copy = self.repository.main_copy();
        write(&main_copy.join(file), contents);
        commit_everything(&main_copy, message)
    }

    fn main_commit(&self) -> String {
        git(&self.repository.main_copy(), &["rev-parse", "main"])
    }

    fn sync(&self) -> BranchSync<'_> {
        BranchSync::new(&self.copy, BRANCH, AFTER_EVENT)
    }

    fn synchronize(&self, method: SyncMethod) -> SyncOutcome {
        self.synchronize_under(method, &NeverStopped)
    }

    fn synchronize_under(&self, method: SyncMethod, watch: &impl ScriptWatch) -> SyncOutcome {
        self.sync().run(method, &self.main_commit(), watch).unwrap()
    }

    fn log(&self, format: &str) -> Vec<String> {
        self.git(&[
            "log",
            "--reverse",
            &format!("--format={format}"),
            &format!("{}..{BRANCH}", self.base),
        ])
        .lines()
        .map(str::to_owned)
        .collect()
    }

    fn git_file(&self, name: &str) -> PathBuf {
        PathBuf::from(self.git(&["rev-parse", "--path-format=absolute", "--git-path", name]))
    }

    fn standing(&self) -> Standing {
        let state = self
            .copy
            .branch_state(BRANCH, &self.base, &self.base)
            .unwrap();
        Standing {
            branch: state.current_branch,
            commit: self.git(&["rev-parse", BRANCH]),
            is_in_the_middle_of_an_operation: state.unfinished_operation.is_some(),
            uncommitted_files: state.uncommitted_files,
            app: read(&self.directory().join("src/app.txt")),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Standing {
    branch: Option<String>,
    commit: String,
    is_in_the_middle_of_an_operation: bool,
    uncommitted_files: Vec<String>,
    app: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reason {
    TimeLimit,
    Request,
    Unknown,
}

struct KilledDuringTheSigning {
    mark: PathBuf,
    lock_left_behind: Option<PathBuf>,
    reason: Reason,
    was_killed: Cell<bool>,
}

impl KilledDuringTheSigning {
    fn of(task: &BranchBehindMain, reason: Reason) -> Self {
        Self {
            mark: task.repository.root().join("signing"),
            lock_left_behind: None,
            reason,
            was_killed: Cell::new(false),
        }
    }
}

impl ScriptWatch for KilledDuringTheSigning {
    fn stop_is_requested(&self) -> bool {
        self.was_killed.get() && self.reason == Reason::Request
    }

    fn time_is_up(&self) -> bool {
        self.was_killed.get() && self.reason == Reason::TimeLimit
    }

    fn start_command(&self, mut git: Command) -> io::Result<Child> {
        let running_git = git.process_group(OWN_PROCESS_GROUP).spawn()?;
        while !self.mark.exists() {
            std::thread::yield_now();
        }
        let group = Pid::from_child(&running_git);
        kill_process_group(group, Signal::KILL).unwrap();
        if let Some(lock) = &self.lock_left_behind {
            write(lock, "");
        }
        self.was_killed.set(true);
        Ok(running_git)
    }

    fn command_ended(&self) {}
}

struct StoppedBeforeTheStart;

impl ScriptWatch for StoppedBeforeTheStart {
    fn stop_is_requested(&self) -> bool {
        true
    }

    fn time_is_up(&self) -> bool {
        false
    }

    fn start_command(&self, git: Command) -> io::Result<Child> {
        panic!("{git:?} started after the stop");
    }

    fn command_ended(&self) {}
}

fn write_program(file: &Path, program: &str) {
    write(file, program);
    fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
}

fn synchronized_commit(outcome: SyncOutcome) -> String {
    match outcome {
        SyncOutcome::Synchronized { commit } => commit,
        other => panic!("not synchronized: {other:#?}"),
    }
}

fn undone(outcome: SyncOutcome) -> UndoneSync {
    match outcome {
        SyncOutcome::Undone(undone_sync) => undone_sync,
        other => panic!("not undone: {other:#?}"),
    }
}

fn main_branch_in(repository: &DemoRepository, base: &str) -> Option<String> {
    let worktree_section = match base {
        "" => String::new(),
        base => format!("base = \"{base}\""),
    };
    repository.copies(&worktree_section).main_branch().unwrap()
}

#[test]
fn main_branch_is_the_base_of_the_settings_or_the_branch_of_the_main_copy() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    git(
        &main_copy,
        &["update-ref", "refs/remotes/origin/main", "HEAD"],
    );
    git(&main_copy, &["branch", "release/2"]);
    git(&main_copy, &["switch", "--quiet", "--create", "develop"]);

    for (base, main_branch) in [
        ("", "refs/heads/develop"),
        ("main", "refs/heads/main"),
        ("release/2", "refs/heads/release/2"),
        ("origin/main", "refs/remotes/origin/main"),
    ] {
        assert_eq!(
            main_branch_in(&repository, base).as_deref(),
            Some(main_branch)
        );
    }
}

#[test]
fn tag_commit_and_head_without_a_branch_give_no_main_branch() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    let commit = git(&main_copy, &["rev-parse", "HEAD"]);
    git(&main_copy, &["tag", "v1"]);
    git(&main_copy, &["branch", "both"]);
    git(&main_copy, &["tag", "both"]);
    git(&main_copy, &["switch", "--quiet", "--detach"]);

    for base in ["", "v1", "both", &commit] {
        assert_eq!(main_branch_in(&repository, base), None, "{base}");
    }
}

#[test]
fn branch_is_behind_by_the_commits_it_does_not_have() {
    let task = BranchBehindMain::new();
    task.commit_in_the_copy("src/feature.txt", "feature\n", "Add the feature");
    let before_the_shift = task.copy.lag_behind(MAIN).unwrap();
    task.commit_in_main("one.txt", "one\n", "Add one");
    let main_commit = task.commit_in_main("two.txt", "two\n", "Add two");

    assert_eq!(
        before_the_shift,
        BranchLag {
            main_commit: task.base.clone(),
            commits_behind: 0,
            common_ancestor: Some(task.base.clone()),
        }
    );
    assert_eq!(
        task.copy.lag_behind(MAIN).unwrap(),
        BranchLag {
            main_commit,
            commits_behind: 2,
            common_ancestor: Some(task.base.clone()),
        }
    );
}

#[test]
fn branch_that_took_main_by_itself_is_not_behind() {
    let task = BranchBehindMain::with_one_commit_on_each_side();
    task.git(&["merge", "--quiet", "--no-edit", "main"]);

    let main_commit = task.main_commit();
    assert_eq!(
        task.copy.lag_behind(MAIN).unwrap(),
        BranchLag {
            main_commit: main_commit.clone(),
            commits_behind: 0,
            common_ancestor: Some(main_commit),
        }
    );
}

#[test]
fn lag_behind_a_remote_branch_is_counted_from_its_last_received_state() {
    let task = BranchBehindMain::new();
    let received = task.commit_in_main("one.txt", "one\n", "Add one");
    task.git(&["update-ref", "refs/remotes/origin/main", &received]);
    task.commit_in_main("two.txt", "two\n", "Add two");

    let lag = task.copy.lag_behind("refs/remotes/origin/main").unwrap();

    assert_eq!(lag.main_commit, received);
    assert_eq!(lag.commits_behind, 1);
}

#[test]
fn rewritten_main_branch_may_have_no_common_ancestor() {
    let task = BranchBehindMain::new();
    let main_copy = task.repository.main_copy();
    git(&main_copy, &["switch", "--quiet", "--orphan", "fresh"]);
    write(&main_copy.join("README.md"), "Fresh start\n");
    commit_everything(&main_copy, "Start again");
    git(&main_copy, &["branch", "--force", "main", "fresh"]);

    let lag = task.copy.lag_behind(MAIN).unwrap();

    assert_eq!(lag.common_ancestor, None);
    assert_eq!(lag.commits_behind, 1);
}

#[test]
fn main_branch_that_is_gone_is_an_error_with_its_name() {
    let task = BranchBehindMain::new();
    git(
        &task.repository.main_copy(),
        &["branch", "--move", "main", "trunk"],
    );

    let refusal = task.copy.lag_behind(MAIN).unwrap_err();

    assert!(
        matches!(&refusal, CopyError::MainBranchNotFound { reference } if reference == MAIN),
        "{refusal}"
    );
}

#[test]
fn rebase_puts_the_commits_of_the_branch_above_main() {
    let task = BranchBehindMain::with_one_commit_on_each_side();
    task.commit_in_the_copy("notes.txt", "notes\n", "Add the notes");

    let commit = synchronized_commit(task.synchronize(SyncMethod::Rebase));

    assert_eq!(
        task.log("%s"),
        ["Add the other file", "Add the feature", "Add the notes"]
    );
    assert_eq!(task.log("%H").last(), Some(&commit));
    assert_eq!(task.copy.lag_behind(MAIN).unwrap().commits_behind, 0);
    assert_eq!(
        task.standing(),
        Standing {
            branch: Some(BRANCH.to_owned()),
            commit,
            is_in_the_middle_of_an_operation: false,
            uncommitted_files: Vec::new(),
            app: "first version\n".to_owned(),
        }
    );
    assert_eq!(read(&task.directory().join("src/other.txt")), "other\n");
}

#[test]
fn merge_keeps_the_commits_of_the_branch_and_adds_one_with_both_parents() {
    let task = BranchBehindMain::with_one_commit_on_each_side();
    let commit_of_the_task = task.copy.head_commit().unwrap();

    let commit = synchronized_commit(task.synchronize(SyncMethod::Merge));

    assert_eq!(
        task.git(&["rev-parse", &format!("{commit}^1"), &format!("{commit}^2")]),
        format!("{commit_of_the_task}\n{}", task.main_commit())
    );
    assert_eq!(task.copy.lag_behind(MAIN).unwrap().commits_behind, 0);
    let standing = task.standing();
    assert_eq!(standing.commit, commit);
    assert_eq!(standing.uncommitted_files, Vec::<String>::new());
    assert!(!standing.is_in_the_middle_of_an_operation);
    assert_eq!(read(&task.directory().join("src/other.txt")), "other\n");
}

#[test]
fn sync_works_without_a_name_in_git_and_signs_as_the_last_committer() {
    for method in BOTH_METHODS {
        let task = BranchBehindMain::with_one_commit_on_each_side();
        write(&task.directory().join("notes.txt"), "notes\n");
        task.git(&["add", "--all"]);
        task.git(&[
            "commit",
            "--quiet",
            "--author=Second Author <second@example.com>",
            "--message=Add the notes",
        ]);
        task.set("user.name", "");
        task.set("user.email", "");

        synchronized_commit(task.synchronize(method));

        let mut expected = vec![
            "Demo Author author@example.com by Demo Author author@example.com: Add the other file",
            "Demo Author author@example.com by Demo Author author@example.com: Add the feature",
            "Second Author second@example.com by Demo Author author@example.com: Add the notes",
        ];
        let merge = format!(
            "Demo Author author@example.com by Demo Author author@example.com: \
             Merge commit '{}' into {BRANCH}",
            task.main_commit()
        );
        if method == SyncMethod::Merge {
            expected.push(&merge);
        }
        let mut commits = task.log("%an %ae by %cn %ce: %s");
        commits.sort();
        expected.sort_unstable();
        assert_eq!(commits, expected);
    }
}

#[test]
fn conflict_names_the_files_and_leaves_the_copy_where_it_was() {
    for method in BOTH_METHODS {
        let task = BranchBehindMain::with_a_conflict();
        task.commit_in_the_copy("заметка о входе.txt", "наша\n", "Add the note");
        task.commit_in_main("заметка о входе.txt", "их\n", "Add another note");
        let standing_before = task.standing();

        let undone_sync = undone(task.synchronize(method));

        let conflicting_files: &[&str] = match method {
            SyncMethod::Rebase => &["src/app.txt"],
            SyncMethod::Merge => &["src/app.txt", "заметка о входе.txt"],
        };
        assert_eq!(undone_sync.conflicting_files, conflicting_files);
        assert!(!undone_sync.timed_out);
        assert!(
            undone_sync
                .output
                .contains("CONFLICT (content): Merge conflict in src/app.txt"),
            "{}",
            undone_sync.output
        );
        for noise in ["hint:", "\r"] {
            assert!(
                !undone_sync.output.contains(noise),
                "{}",
                undone_sync.output
            );
        }
        assert_eq!(task.standing(), standing_before);
        assert!(!task.git_file("MERGE_HEAD").exists());
    }
}

#[test]
fn hooks_of_the_repository_do_not_run() {
    for method in BOTH_METHODS {
        let task = BranchBehindMain::with_one_commit_on_each_side();
        let hooks = task.repository.main_copy().join(".git/hooks");
        let trace = task.repository.root().join("hooks.log");
        for hook in HOOKS_OF_A_SYNC {
            write_program(
                &hooks.join(hook),
                &format!("#!/bin/sh\necho {hook} >> '{}'\nexit 1\n", trace.display()),
            );
        }

        synchronized_commit(task.synchronize(method));

        assert!(!trace.exists(), "{}", read(&trace));
    }
}

#[test]
fn settings_of_the_user_do_not_change_what_a_rebase_does() {
    let task = BranchBehindMain::new();
    task.commit_in_the_copy(
        "src/feature.txt",
        "feature\n",
        "Add the feature\n\n# Why\nBecause.",
    );
    task.git(&["branch", "kept-by-the-agent"]);
    let commit_kept_by_the_agent = task.copy.head_commit().unwrap();
    task.commit_in_the_copy(
        "src/feature.txt",
        "better feature\n",
        "fixup! Add the feature",
    );
    task.git(&["switch", "--quiet", "--create", "side", &task.base]);
    task.commit_in_the_copy("side.txt", "side\n", "Add the side");
    task.git(&["switch", "--quiet", BRANCH]);
    task.git(&["merge", "--quiet", "--no-edit", "side"]);
    task.commit_in_main("src/other.txt", "other\n", "Add the other file");
    for (setting, value) in [
        ("rebase.autoSquash", "true"),
        ("rebase.rebaseMerges", "true"),
        ("rebase.updateRefs", "true"),
        ("commit.cleanup", "strip"),
        ("core.editor", "false"),
    ] {
        task.set(setting, value);
    }

    synchronized_commit(task.synchronize(SyncMethod::Rebase));

    let mut subjects = task.log("%s");
    subjects.sort();
    assert_eq!(
        subjects,
        [
            "Add the feature",
            "Add the other file",
            "Add the side",
            "fixup! Add the feature"
        ]
    );
    assert!(task.log("%B").contains(&"# Why".to_owned()));
    assert_eq!(
        task.git(&["rev-parse", "kept-by-the-agent"]),
        commit_kept_by_the_agent
    );
}

#[test]
fn settings_of_the_user_do_not_change_what_a_merge_does() {
    let task = BranchBehindMain::with_one_commit_on_each_side();
    for (setting, value) in [
        ("merge.ff", "only"),
        ("core.editor", "false"),
        (
            &format!("branch.{BRANCH}.mergeOptions"),
            "--squash --no-commit --edit",
        ),
    ] {
        task.set(setting, value);
    }

    let commit = synchronized_commit(task.synchronize(SyncMethod::Merge));

    assert_eq!(
        task.git(&["rev-parse", &format!("{commit}^2")]),
        task.main_commit()
    );
}

#[test]
fn conflict_leaves_no_recorded_resolution_in_the_repository() {
    for method in BOTH_METHODS {
        let task = BranchBehindMain::with_a_conflict();
        task.set("rerere.enabled", "true");

        undone(task.synchronize(method));

        assert!(!task.repository.main_copy().join(".git/rr-cache").exists());
    }
}

#[test]
fn uncommitted_change_is_neither_stashed_nor_lost() {
    for method in BOTH_METHODS {
        let task = BranchBehindMain::with_a_conflict();
        task.set("rebase.autoStash", "true");
        task.set("merge.autoStash", "true");
        write(&task.directory().join("README.md"), "left uncommitted\n");
        let standing_before = task.standing();

        undone(task.synchronize(method));

        assert_eq!(standing_before.uncommitted_files, ["README.md"]);
        assert_eq!(task.standing(), standing_before);
        assert_eq!(
            read(&task.directory().join("README.md")),
            "left uncommitted\n"
        );
        assert_eq!(task.git(&["stash", "list"]), "");
    }
}

#[test]
fn sync_starts_no_maintenance_of_the_repository() {
    for method in BOTH_METHODS {
        let task = BranchBehindMain::with_one_commit_on_each_side();
        task.set("maintenance.autoDetach", "false");
        task.set("maintenance.commit-graph.enabled", "true");
        task.set("maintenance.commit-graph.auto", "-1");

        synchronized_commit(task.synchronize(method));

        let written_by_the_maintenance = task
            .repository
            .main_copy()
            .join(".git/objects/info/commit-graphs");
        assert!(!written_by_the_maintenance.exists());
    }
}

#[test]
fn commits_are_signed_when_the_settings_ask_for_it() {
    for method in BOTH_METHODS {
        let task = BranchBehindMain::with_one_commit_on_each_side();
        task.sign_commits_with(SIGNING_PROGRAM);

        let commit = synchronized_commit(task.synchronize(method));

        assert!(
            task.git(&["cat-file", "commit", &commit])
                .contains("signed by the demo program")
        );
    }
}

#[test]
fn refused_signature_undoes_the_sync_and_names_no_files() {
    for method in BOTH_METHODS {
        let task = BranchBehindMain::with_one_commit_on_each_side();
        task.sign_commits_with(REFUSING_PROGRAM);
        let standing_before = task.standing();

        let undone_sync = undone(task.synchronize(method));

        assert_eq!(undone_sync.conflicting_files, Vec::<String>::new());
        assert!(
            undone_sync.output.contains("the key is locked"),
            "{}",
            undone_sync.output
        );
        assert_eq!(task.standing(), standing_before);
        assert!(!task.directory().join("src/other.txt").exists());
    }
}

#[test]
fn sync_that_outlives_its_time_limit_is_undone_and_can_run_again() {
    for method in BOTH_METHODS {
        let task = BranchBehindMain::with_one_commit_on_each_side();
        task.sign_commits_with(HANGING_PROGRAM);
        let standing_before = task.standing();

        let undone_sync = undone(task.synchronize_under(
            method,
            &KilledDuringTheSigning::of(&task, Reason::TimeLimit),
        ));

        assert!(undone_sync.timed_out);
        assert_eq!(task.standing(), standing_before);
        assert!(!task.directory().join("src/other.txt").exists());
        task.set("commit.gpgSign", "false");
        synchronized_commit(task.synchronize(method));
    }
}

#[test]
fn killed_git_without_a_known_reason_is_neither_a_timeout_nor_a_stop() {
    let task = BranchBehindMain::with_one_commit_on_each_side();
    task.sign_commits_with(HANGING_PROGRAM);
    let standing_before = task.standing();

    let undone_sync = undone(task.synchronize_under(
        SyncMethod::Rebase,
        &KilledDuringTheSigning::of(&task, Reason::Unknown),
    ));

    assert!(!undone_sync.timed_out);
    assert_eq!(task.standing(), standing_before);
}

#[test]
fn stop_undoes_the_sync_in_progress() {
    for method in BOTH_METHODS {
        let task = BranchBehindMain::with_one_commit_on_each_side();
        task.sign_commits_with(HANGING_PROGRAM);
        let standing_before = task.standing();

        let outcome =
            task.synchronize_under(method, &KilledDuringTheSigning::of(&task, Reason::Request));

        assert_eq!(outcome, SyncOutcome::Stopped);
        assert_eq!(task.standing(), standing_before);
    }
}

#[test]
fn stop_before_the_start_does_not_start_git() {
    let task = BranchBehindMain::with_one_commit_on_each_side();

    let outcome = task.synchronize_under(SyncMethod::Rebase, &StoppedBeforeTheStart);

    assert_eq!(outcome, SyncOutcome::Stopped);
}

#[test]
fn locks_of_the_killed_git_do_not_stop_the_return() {
    for lock in [
        "index.lock",
        "HEAD.lock",
        "refs/heads/task/7-fix-login.lock",
    ] {
        let task = BranchBehindMain::with_one_commit_on_each_side();
        task.sign_commits_with(HANGING_PROGRAM);
        let standing_before = task.standing();
        let lock = task.git_file(lock);

        undone(task.synchronize_under(
            SyncMethod::Rebase,
            &KilledDuringTheSigning {
                lock_left_behind: Some(lock.clone()),
                ..KilledDuringTheSigning::of(&task, Reason::TimeLimit)
            },
        ));

        assert_eq!(task.standing(), standing_before);
        assert!(!lock.exists());
    }
}

#[test]
fn lock_of_another_git_process_stays() {
    let task = BranchBehindMain::with_one_commit_on_each_side();
    let lock = task.git_file("index.lock");
    write(&lock, "");

    let refusal = task
        .sync()
        .run(SyncMethod::Rebase, &task.main_commit(), &NeverStopped)
        .unwrap_err();

    assert!(matches!(refusal, CopyError::GitFailed { .. }), "{refusal}");
    assert!(lock.exists());
}

#[test]
fn sync_interrupted_with_the_daemon_is_undone_after_the_restart() {
    for command in ["rebase", "merge"] {
        let task = BranchBehindMain::with_a_conflict();
        let standing_before = task.standing();
        task.copy
            .save_checkpoint(Checkpoint::BeforeSync {
                after_event: AFTER_EVENT,
            })
            .unwrap();
        stop_git_on_a_conflict(task.directory(), &[command, "main"]);
        assert!(task.standing().is_in_the_middle_of_an_operation);
        write(&task.git_file("index.lock"), "");

        task.sync().undo_after_killed_git().unwrap();

        assert_eq!(task.standing(), standing_before);
    }
}

#[test]
fn copy_on_another_branch_is_not_synchronized() {
    let task = BranchBehindMain::with_one_commit_on_each_side();
    let commit_of_the_task = task.copy.head_commit().unwrap();
    task.git(&["switch", "--quiet", "--create", "experiment"]);
    let commit_of_the_experiment = task.commit_in_the_copy("try.txt", "try\n", "Try it");

    let refusal = task
        .sync()
        .run(SyncMethod::Rebase, &task.main_commit(), &NeverStopped)
        .unwrap_err();

    assert!(
        matches!(&refusal, CopyError::NotOnBranchOfTask { branch } if branch == BRANCH),
        "{refusal}"
    );
    assert_eq!(
        task.git(&["rev-parse", BRANCH, "experiment"]),
        format!("{commit_of_the_task}\n{commit_of_the_experiment}")
    );
}
