mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;
use std::path::{Path, PathBuf};

use artel_proto::{
    AttentionReason, CheckedBranch, ChosenAnswer, Event, EventKind, OperatorClient, TaskOutcome,
};
use daemon_stage::{git, write};
use task_client::{
    client_after_a_restart, client_with_the_project, created_task_on, only_attention_item,
    refusal_of, soon,
};
use task_stage::{PROJECT, SCRIPTED_AGENT, TASK_TITLE, TaskStage, events_named};

const BRANCH: &str = "feature/login";

const CHECKED_STEP_THEN_REVIEW: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["test -f feature.txt", "test -f login.txt"]
base_gate = false

[[step]]
id = "review"
role = "review"
instruction = "Review the feature."
"#;

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const EARLIER_COMMITS: [(&str, bool); 3] = [
    ("Add login.txt", true),
    ("Add tests/login.txt", true),
    ("Add tests/logout.txt", true),
];

const PROTECTED_AND_COUNTED_TESTS: &str =
    "[gate]\nprotect = [\"tests/**\"]\ncount = \"ls tests | wc -l\"\n";

struct StageWithAFinishedBranch {
    stage: TaskStage,
    commit_the_branch_left_the_main_one_at: String,
}

impl StageWithAFinishedBranch {
    fn of(stage: TaskStage) -> Self {
        stage.commit_into_repository("tests/login.txt", "strict\n");
        let repository = stage.repository();
        let commit_the_branch_left_the_main_one_at = git(&repository, &["rev-parse", "HEAD"]);
        git(&repository, &["switch", "--quiet", "--create", BRANCH]);
        stage.commit_into_repository("login.txt", "login form\n");
        stage.commit_into_repository("tests/login.txt", "changed before the task\n");
        stage.commit_into_repository("tests/logout.txt", "added before the task\n");
        git(&repository, &["switch", "--quiet", "main"]);
        Self {
            stage,
            commit_the_branch_left_the_main_one_at,
        }
    }

    fn with_one_agent(scenario: &str) -> Self {
        let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
        stage.write_workflow("feature", ONE_STEP);
        Self::of(stage)
    }

    fn tip_of_the_branch(&self) -> String {
        git(&self.stage.repository(), &["rev-parse", BRANCH])
    }

    fn file_that_ends_the_setup(&self) -> PathBuf {
        self.stage.root().join("setup-may-end")
    }

    fn let_the_setup_wait_for_a_file(&self) {
        let setup = format!(
            "until [ -e '{}' ]; do sleep 0.02; done",
            self.file_that_ends_the_setup().display()
        );
        self.stage
            .write_project_config(&format!("[worktree]\nsetup = [{setup:?}]\n"));
    }

    fn copy_on_the_disk(&self) -> PathBuf {
        self.stage
            .stage
            .data_directory()
            .join("projects")
            .join(PROJECT)
            .join("worktrees")
            .join(format!("{PROJECT}-1"))
    }
}

async fn refusal_to_start_on(client: &mut OperatorClient, branch: &str) -> String {
    refusal_of(soon(client.create_task(PROJECT, "feature", TASK_TITLE, Some(branch))).await)
}

fn outcome_of_the_task(events: &[Event]) -> Option<TaskOutcome> {
    events.iter().find_map(|event| match event.occurrence.kind {
        EventKind::TaskClosed { outcome, .. } => Some(outcome),
        _ => None,
    })
}

fn branch_and_base_of_the_copy(events: &[Event]) -> (String, String) {
    let [created] = events_named(events, "copy_created")[..] else {
        panic!("one copy is created");
    };
    let EventKind::CopyCreated { branch, base, .. } = &created.occurrence.kind else {
        panic!("not a creation of a copy");
    };
    (branch.clone(), base.clone())
}

fn branch_checks(events: &[Event]) -> Vec<CheckedBranch> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::BranchChecked(checked_branch) => Some(checked_branch.clone()),
            _ => None,
        })
        .collect()
}

fn commits_and_marks(checked_branch: &CheckedBranch) -> Vec<(&str, bool)> {
    checked_branch
        .commits
        .iter()
        .map(|commit| (commit.subject.as_str(), commit.earlier))
        .collect()
}

fn numbers_of_tests(events: &[Event]) -> Vec<Option<u64>> {
    events_named(events, "check_command_finished")
        .into_iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::CheckCommandFinished {
                tests: tests @ Some(_),
                ..
            } => Some(tests),
            _ => None,
        })
        .collect()
}

fn protected_files_found(events: &[Event]) -> Vec<Vec<String>> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::StepChecked {
                protected_files, ..
            } => Some(protected_files.clone()),
            _ => None,
        })
        .collect()
}

fn branches_of(repository: &Path) -> String {
    git(
        repository,
        &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
    )
}

#[tokio::test]
async fn task_goes_through_on_the_branch_and_the_work_before_it_is_not_taken_for_a_change() {
    let stage = StageWithAFinishedBranch::of(TaskStage::with_agents(
        env!("CARGO_BIN_EXE_arteld"),
        &[
            ("builder", "work-committed-at-once"),
            ("reviewer", "step-done"),
        ],
        "implement = [\"builder\"]\nreview = [\"reviewer\"]",
    ));
    let tip_before_the_task = stage.tip_of_the_branch();
    let first_commit = &stage.commit_the_branch_left_the_main_one_at;
    let task_stage = &stage.stage;
    task_stage.write_project_config(PROTECTED_AND_COUNTED_TESTS);
    task_stage.write_workflow("feature", CHECKED_STEP_THEN_REVIEW);
    let mut client = client_with_the_project(task_stage).await;

    created_task_on(&mut client, "feature", Some(BRANCH)).await;
    let events = task_stage.events_with(1, "task_closed");

    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
    assert!(events_named(&events, "attention_raised").is_empty());
    assert_eq!(
        branch_and_base_of_the_copy(&events),
        (BRANCH.to_owned(), tip_before_the_task.clone())
    );
    assert_eq!(
        protected_files_found(&events),
        [Vec::<String>::new(), Vec::new()]
    );
    assert_eq!(numbers_of_tests(&events), [Some(2), Some(2)]);
    assert_eq!(branches_of(&task_stage.repository()), "feature/login\nmain");
    assert_eq!(
        git(
            &task_stage.repository(),
            &[
                "log",
                "--format=%s",
                &format!("{tip_before_the_task}..{BRANCH}")
            ]
        ),
        "Add the cursor"
    );

    let first_prompt = task_stage.prompt_of_turn("builder", 1);
    let (briefing, step_brief) = first_prompt
        .split_once("\n\nTask: Add the cursor\n\n")
        .expect("the step brief follows the briefing");
    assert_eq!(step_brief, "Implement the feature.");
    assert!(
        briefing.starts_with(&format!(
            "The task started on branch `feature/login`, which existed before the task and may \
             already hold work.\n\n\
             Changes of the working copy since commit `{first_commit}`:\n"
        )),
        "briefing: {briefing}"
    );
    assert!(
        briefing.contains("+added before the task"),
        "briefing: {briefing}"
    );

    let first_prompt_of_the_second_role = task_stage.prompt_of_turn("reviewer", 1);
    assert!(
        first_prompt_of_the_second_role.starts_with(&format!(
            "You continue a task that another session worked on.\n\n\
             The task started on branch `feature/login`, which existed before the task and may \
             already hold work.\n\n\
             Steps passed so far:\n\
             - `implement`: The cursor is added.\n\n\
             Changes of the working copy since commit `{first_commit}`:\n"
        )),
        "prompt: {first_prompt_of_the_second_role}"
    );
    assert!(
        first_prompt_of_the_second_role.contains("+cursor"),
        "prompt: {first_prompt_of_the_second_role}"
    );
}

#[tokio::test]
async fn branch_behind_main_catches_up_and_its_earlier_commits_stay_told_from_the_new_ones() {
    for (scenario, commits_of_the_task) in [
        ("work-committed-at-once", &[("Add the cursor", false)][..]),
        ("step-done", &[]),
    ] {
        let stage = StageWithAFinishedBranch::with_one_agent(scenario);
        let tip_before_the_task = stage.tip_of_the_branch();
        stage.stage.commit_into_repository("main.txt", "from main");
        let mut client = client_with_the_project(&stage.stage).await;

        let task = created_task_on(&mut client, "feature", Some(BRANCH)).await;
        let events = stage.stage.events_with(1, "task_closed");
        let shown = soon(client.show_task(&task)).await.unwrap();

        assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
        let [behind_main, caught_up] = &branch_checks(&events)[..] else {
            panic!("the branch is checked before and after the sync: {events:#?}");
        };
        let expected = [&EARLIER_COMMITS, commits_of_the_task].concat();
        assert_eq!(behind_main.lag.as_ref().unwrap().commits_behind, 1);
        assert_eq!(commits_and_marks(behind_main), expected);
        assert_eq!(behind_main.commits[2].commit, tip_before_the_task);
        assert_eq!(caught_up.lag, None);
        assert_eq!(commits_and_marks(caught_up), expected);
        assert_ne!(caught_up.commits[2].commit, tip_before_the_task);
        assert_eq!(shown.branch.unwrap().last_check.as_ref(), Some(caught_up));
    }
}

#[tokio::test]
async fn branch_that_cannot_be_taken_is_refused_before_the_task_is_created() {
    let stage = StageWithAFinishedBranch::with_one_agent("hold");
    let repository = stage.stage.repository();
    let own_directory = stage.stage.root().join("own-copy");
    git(
        &repository,
        &[
            "worktree",
            "add",
            "--quiet",
            "-b",
            "own-work",
            own_directory.to_str().unwrap(),
        ],
    );
    let mut client = client_with_the_project(&stage.stage).await;

    let refusals = [
        refusal_to_start_on(&mut client, "no-such-branch").await,
        refusal_to_start_on(&mut client, "main").await,
        refusal_to_start_on(&mut client, "own-work").await,
    ];

    assert_eq!(
        refusals,
        [
            "there is no local branch no-such-branch in the repository".to_owned(),
            "branch main is the main branch of the project, a task does not work on it: \
             the main branch is `worktree.base` or, without it, the branch the repository stands on"
                .to_owned(),
            format!(
                "branch own-work is open in {}: switch that directory to another branch first",
                own_directory.display()
            ),
        ]
    );
    assert!(stage.stage.events_of_the_task().is_empty());
    assert!(soon(client.list_tasks(None)).await.unwrap().is_empty());
    assert_eq!(branches_of(&repository), "feature/login\nmain\nown-work");
}

#[tokio::test]
async fn branch_of_an_open_task_is_refused_by_the_name_of_the_task() {
    let stage = StageWithAFinishedBranch::with_one_agent("hold");
    stage.let_the_setup_wait_for_a_file();
    let mut client = client_with_the_project(&stage.stage).await;
    created_task_on(&mut client, "feature", Some(BRANCH)).await;

    let refusal_before_the_copy_is_ready = refusal_to_start_on(&mut client, BRANCH).await;
    write(&stage.file_that_ends_the_setup(), "");
    stage.stage.events_with(1, "turn_started");
    let refusal_during_the_turn = refusal_to_start_on(&mut client, BRANCH).await;

    let belongs_to_the_task = "branch feature/login belongs to task web/1, which is not closed";
    assert_eq!(refusal_before_the_copy_is_ready, belongs_to_the_task);
    assert_eq!(refusal_during_the_turn, belongs_to_the_task);
}

#[tokio::test]
async fn branch_of_a_done_task_is_free_as_soon_as_the_copy_of_the_task_is_removed() {
    let stage = StageWithAFinishedBranch::with_one_agent("work-committed-at-once");
    let mut client = client_with_the_project(&stage.stage).await;
    let task = created_task_on(&mut client, "feature", Some(BRANCH)).await;
    stage.stage.events_with(2, "copy_script_finished");

    let refusal_beside_the_copy = refusal_to_start_on(&mut client, BRANCH).await;
    soon(client.remove_copy(&task, false)).await.unwrap();
    let second_task = created_task_on(&mut client, "feature", Some(BRANCH)).await;

    assert_eq!(
        refusal_beside_the_copy,
        format!(
            "branch feature/login is open in {}: switch that directory to another branch first",
            stage.copy_on_the_disk().display()
        )
    );
    assert_eq!(second_task.task, 2);
}

#[tokio::test]
async fn copy_begun_before_a_restart_is_finished_on_the_same_branch() {
    let mut stage = StageWithAFinishedBranch::with_one_agent("work-committed-at-once");
    let tip_before_the_task = stage.tip_of_the_branch();
    stage.let_the_setup_wait_for_a_file();
    let mut client = client_with_the_project(&stage.stage).await;
    created_task_on(&mut client, "feature", Some(BRANCH)).await;
    let copy_on_the_disk = stage.copy_on_the_disk();
    task_stage::wait_until("the creation of the copy", || {
        copy_on_the_disk.join("login.txt").exists()
    });

    stage.stage.kill_daemon();
    write(&stage.file_that_ends_the_setup(), "");
    stage.stage.start_daemon_again();
    client_after_a_restart(&stage.stage).await;
    let events = stage.stage.events_with(1, "task_closed");

    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
    assert_eq!(
        branch_and_base_of_the_copy(&events),
        (BRANCH.to_owned(), tip_before_the_task)
    );
    assert_eq!(
        branches_of(&stage.stage.repository()),
        "feature/login\nmain"
    );
    assert!(
        stage
            .stage
            .prompt_of_turn(SCRIPTED_AGENT, 1)
            .starts_with("The task started on branch `feature/login`")
    );
}

#[tokio::test]
async fn branch_taken_after_the_creation_of_the_task_waits_for_the_human_and_is_tried_again() {
    let stage = StageWithAFinishedBranch::with_one_agent("work-committed-at-once");
    let repository = stage.stage.repository();
    stage
        .stage
        .write_project_config("[worktree]\nbase = \"main\"\ncopy = [\"local.toml\"]\n");
    let mut client = client_with_the_project(&stage.stage).await;
    let task = created_task_on(&mut client, "feature", Some(BRANCH)).await;
    stage.stage.events_with_attention(1, "copy_setup_failed");
    let failure_without_the_file = only_attention_item(&mut client).await;
    fs::write(repository.join("local.toml"), "token = \"local\"\n").unwrap();
    git(&repository, &["switch", "--quiet", BRANCH]);
    let retry = ChosenAnswer::Option("retry".to_owned());

    soon(client.answer_attention(&task, failure_without_the_file.number, retry.clone()))
        .await
        .unwrap();
    stage.stage.events_with_attention(2, "copy_setup_failed");
    let failure_beside_the_main_copy = only_attention_item(&mut client).await;
    git(&repository, &["switch", "--quiet", "main"]);
    soon(client.answer_attention(&task, failure_beside_the_main_copy.number, retry))
        .await
        .unwrap();
    let events = stage.stage.events_with(1, "task_closed");

    assert_eq!(
        failure_beside_the_main_copy.reason,
        AttentionReason::CopySetupFailed
    );
    assert_eq!(
        failure_beside_the_main_copy.output,
        Some(format!(
            "the working copy could not be created: branch feature/login is open in {}: \
             switch that directory to another branch first",
            repository.display()
        ))
    );
    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
    assert_eq!(branch_and_base_of_the_copy(&events).0, BRANCH);
}
