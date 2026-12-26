mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use artel_proto::{
    AcceptedWork, CheckKind, ChosenAnswer, ContinuedTask, Event, EventKind, Occurrence,
    OperatorClient, ReviewRemark, SavedWork, TaskAddress, TaskOutcome, UncommittedWork,
};
use daemon_stage::raw_connection::{REFUSED, RawConnection};
use daemon_stage::{git, write};
use serde_json::json;
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, created_task_on,
    only_attention_item, refusal_of, soon,
};
use task_stage::{PROJECT, SCRIPTED_AGENT, TASK_TITLE, TaskStage, events_named, wait_until};

const BRANCH: &str = "task/1-add-the-cursor";

const GATED_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["test -f tests/login.txt"]
"#;

const PROTECTED_AND_COUNTED_TESTS: &str =
    "[gate]\nprotect = [\"tests/**\"]\ncount = \"ls tests | wc -l\"\n";

const UNFINISHED_FILES: [(&str, &str); 3] = [
    ("feature.txt", "half of the cursor\n"),
    ("notes.txt", "half of the notes\n"),
    ("tests/login.txt", "weakened\n"),
];

struct StageWithUnfinishedWork {
    stage: TaskStage,
}

impl StageWithUnfinishedWork {
    fn new() -> Self {
        let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "unfinished-work");
        stage.commit_into_repository("tests/login.txt", "strict\n");
        stage.write_workflow("feature", GATED_STEP);
        let stage = Self { stage };
        stage.let_the_setup(&[]);
        stage
    }

    fn let_the_setup(&self, commands: &[String]) {
        self.stage.write_project_config(&format!(
            "{PROTECTED_AND_COUNTED_TESTS}[worktree]\nsetup = {commands:?}\n"
        ));
    }

    fn let_the_setup_wait_for_a_file(&self) {
        self.let_the_setup(&[format!(
            "until [ -e '{}' ]; do sleep 0.02; done",
            self.file_that_ends_the_setup().display()
        )]);
    }

    fn file_that_ends_the_setup(&self) -> PathBuf {
        self.stage.root().join("setup-may-end")
    }

    fn directory_of_the_copy_of(&self, task: u64) -> PathBuf {
        self.stage
            .stage
            .data_directory()
            .join("projects")
            .join(PROJECT)
            .join("worktrees")
            .join(format!("{PROJECT}-{task}"))
    }

    async fn task_abandoned_half_way(&self, client: &mut OperatorClient) -> TaskAddress {
        let task = created_task(client, "feature").await;
        let copy = self.directory_of_the_copy_of(task.task);
        wait_until("the last edit of the agent", || {
            fs::read_to_string(copy.join("tests/login.txt"))
                .is_ok_and(|contents| contents == "weakened\n")
        });
        soon(client.abandon_task(&task)).await.unwrap();
        self.stage.events_with(2, "copy_script_finished");
        add_remark(client, &task).await;
        task
    }

    fn write_the_end_of_an_abandoned_task(&self, task: u64) {
        let last_event = self.stage.events().pop().unwrap();
        let closing = Event::new(
            last_event.sequence_number + 1,
            PROJECT,
            Occurrence {
                task: Some(task),
                ..Occurrence::new(
                    last_event.occurrence.time,
                    EventKind::TaskClosed {
                        outcome: TaskOutcome::Abandoned,
                        steps: 0,
                        returns: 0,
                        agent_milliseconds: 0,
                        human_wait_milliseconds: 0,
                    },
                )
            },
            None,
        );
        let journal = self
            .stage
            .stage
            .data_directory()
            .join("projects")
            .join(PROJECT)
            .join("journal");
        let last_day = fs::read_dir(journal)
            .unwrap()
            .map(|day_file| day_file.unwrap().path())
            .max()
            .unwrap();
        let line = serde_json::to_string(&closing).unwrap();
        writeln!(
            fs::File::options().append(true).open(last_day).unwrap(),
            "{line}"
        )
        .unwrap();
    }

    fn refusal_to_reopen(&self, task: &TaskAddress) -> String {
        let answer = RawConnection::greeted(&self.stage.stage).answer_to(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "task.reopen",
            "params": {"project": task.project, "task": task.task},
        }));
        assert_eq!(answer["error"]["code"], REFUSED, "answer: {answer}");
        answer["error"]["message"].as_str().unwrap().to_owned()
    }

    fn file_of_the_branch(&self, file: &str) -> String {
        self.file_in(BRANCH, file)
    }

    fn file_in(&self, revision: &str, file: &str) -> String {
        git(
            &self.stage.repository(),
            &["show", &format!("{revision}:{file}")],
        )
    }
}

async fn add_remark(client: &mut OperatorClient, task: &TaskAddress) {
    soon(client.add_remark(ReviewRemark {
        project: task.project.clone(),
        task: task.task,
        text: "Finish the cursor".to_owned(),
        file: None,
        line: None,
    }))
    .await
    .unwrap();
}

async fn reopened(client: &mut OperatorClient, task: &TaskAddress) -> TaskAddress {
    reopened_with(client, task, false).await
}

async fn reopened_with(
    client: &mut OperatorClient,
    task: &TaskAddress,
    discard_changes: bool,
) -> TaskAddress {
    let next_task = soon(client.reopen_task(task, None, discard_changes))
        .await
        .unwrap();
    TaskAddress {
        project: next_task.project,
        task: next_task.task,
    }
}

async fn accept_the_only_question(client: &mut OperatorClient, task: &TaskAddress) -> String {
    let stop = only_attention_item(client).await;
    soon(client.answer_attention(task, stop.number, ChosenAnswer::Option("accept".to_owned())))
        .await
        .unwrap();
    stop.question
}

fn continued_by(events: &[Event], task: u64) -> (u64, ContinuedTask) {
    events
        .iter()
        .filter(|event| event.occurrence.task == Some(task))
        .find_map(|event| match &event.occurrence.kind {
            EventKind::TaskCreated {
                continues: Some(continued_task),
                ..
            } => Some((event.sequence_number, continued_task.clone())),
            _ => None,
        })
        .expect("the task continues another one")
}

fn first_checkpoint_of(events: &[Event], task: u64) -> Option<String> {
    events_named(events, "checkpoint_saved")
        .into_iter()
        .find(|event| event.occurrence.task == Some(task))
        .and_then(|event| match &event.occurrence.kind {
            EventKind::CheckpointSaved { commit, .. } => commit.clone(),
            _ => None,
        })
}

fn checks_before_the_first_turn_of(events: &[Event], task: u64) -> Vec<CheckKind> {
    events
        .iter()
        .filter(|event| event.occurrence.task == Some(task))
        .take_while(|event| event.occurrence.kind != EventKind::TurnStarted)
        .filter_map(|event| match event.occurrence.kind {
            EventKind::CheckFinished { check, .. } => Some(check),
            _ => None,
        })
        .collect()
}

fn outcomes(events: &[Event]) -> Vec<(Option<u64>, TaskOutcome)> {
    events
        .iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::TaskClosed { outcome, .. } => Some((event.occurrence.task, outcome)),
            _ => None,
        })
        .collect()
}

fn tasks_with_a_removed_copy(events: &[Event]) -> Vec<Option<u64>> {
    events_named(events, "copy_removed")
        .into_iter()
        .map(|event| event.occurrence.task)
        .collect()
}

#[tokio::test]
async fn abandoned_task_goes_on_with_its_files_and_its_edit_of_a_test_is_still_shown() {
    let stage = StageWithUnfinishedWork::new();
    let mut client = client_with_the_project(&stage.stage).await;
    let abandoned = stage.task_abandoned_half_way(&mut client).await;

    let next_task = reopened(&mut client, &abandoned).await;
    stage.stage.events_with_attention(1, "gate_protection");
    let question = accept_the_only_question(&mut client, &next_task).await;
    let events = stage.stage.events_with(2, "task_closed");
    let shown = soon(client.show_task(&next_task)).await.unwrap();

    let (creation, continued_task) = continued_by(&events, 2);
    let saved_work = SavedWork {
        checkpoint: format!("refs/checkpoints/1/before-reopening-{creation}"),
        uncommitted: UncommittedWork::CarriedOver,
    };
    assert_eq!(
        continued_task,
        ContinuedTask {
            task: 1,
            copy_of_task: None,
            saved_work: Some(saved_work.clone()),
            accepted_work: Some(AcceptedWork {
                commit: first_checkpoint_of(&events, 1),
                tests: Some(1),
                main_commits_not_counted: Vec::new(),
            }),
        }
    );
    assert_eq!(shown.saved_work, Some(saved_work));
    let prompt = stage.stage.prompt_of_turn(SCRIPTED_AGENT, 2);
    for change in [
        "+half of the cursor",
        "+half of the notes",
        "-strict\n+weakened",
    ] {
        assert!(prompt.contains(change), "{change}: {prompt}");
    }
    assert_eq!(
        checks_before_the_first_turn_of(&events, 1),
        [CheckKind::BaseGate, CheckKind::TestCount]
    );
    assert_eq!(checks_before_the_first_turn_of(&events, 2), []);
    assert_eq!(
        question,
        "Protected files changed: tests/login.txt. Accept this and pass step `implement`?"
    );
    assert_eq!(
        outcomes(&events),
        [
            (Some(1), TaskOutcome::Abandoned),
            (Some(2), TaskOutcome::Done)
        ]
    );
    assert_eq!(tasks_with_a_removed_copy(&events), [Some(1)]);
    for (file, contents) in UNFINISHED_FILES {
        assert_eq!(stage.file_of_the_branch(file), contents.trim_end());
    }
}

#[tokio::test]
async fn files_are_in_place_before_the_setup_unless_the_human_leaves_them_behind() {
    for (discard_changes, uncommitted, seen_by_the_setup) in [
        (false, UncommittedWork::CarriedOver, "half of the cursor\n"),
        (
            true,
            UncommittedWork::LeftInTheCheckpoint,
            "draft of the cursor\n",
        ),
    ] {
        let stage = StageWithUnfinishedWork::new();
        let mut client = client_with_the_project(&stage.stage).await;
        let abandoned = stage.task_abandoned_half_way(&mut client).await;
        let seen = stage.stage.root().join("seen-by-the-setup");
        stage.let_the_setup(&[format!("cat feature.txt > '{}'", seen.display())]);

        reopened_with(&mut client, &abandoned, discard_changes).await;
        let events = stage.stage.events_with(3, "copy_script_finished");

        let (_, continued_task) = continued_by(&events, 2);
        let saved_work = continued_task.saved_work.unwrap();
        assert_eq!(saved_work.uncommitted, uncommitted);
        assert_eq!(fs::read_to_string(&seen).unwrap(), seen_by_the_setup);
        for (file, contents) in UNFINISHED_FILES {
            assert_eq!(
                stage.file_in(&saved_work.checkpoint, file),
                contents.trim_end()
            );
        }
    }
}

#[tokio::test]
async fn files_left_after_a_done_task_go_on_and_are_not_taken_for_edits_of_the_agent() {
    let stage = StageWithUnfinishedWork::new();
    let mut client = client_with_the_project(&stage.stage).await;
    let abandoned = stage.task_abandoned_half_way(&mut client).await;
    let done = reopened(&mut client, &abandoned).await;
    stage.stage.events_with_attention(1, "gate_protection");
    accept_the_only_question(&mut client, &done).await;
    stage.stage.events_with(4, "copy_script_finished");
    let copy = stage.directory_of_the_copy_of(done.task);
    write(&copy.join("tests/login.txt"), "rewritten by the human\n");
    write(&copy.join("idea.txt"), "idea of the human\n");
    add_remark(&mut client, &done).await;

    reopened(&mut client, &done).await;
    let events = stage.stage.events_with(3, "turn_started");

    let (_, continued_task) = continued_by(&events, 3);
    assert_eq!(continued_task.accepted_work, None);
    assert_eq!(
        continued_task.saved_work.unwrap().uncommitted,
        UncommittedWork::CarriedOver
    );
    let next_copy = stage.directory_of_the_copy_of(3);
    assert_eq!(
        fs::read_to_string(next_copy.join("idea.txt")).unwrap(),
        "idea of the human\n"
    );
    assert_eq!(
        checks_before_the_first_turn_of(&events, 3),
        [CheckKind::BaseGate, CheckKind::TestCount]
    );
    let checkpoint = first_checkpoint_of(&events, 3).unwrap();
    assert_eq!(
        stage.file_in(&checkpoint, "tests/login.txt"),
        "rewritten by the human"
    );
}

#[tokio::test]
async fn copy_whose_files_cannot_move_is_refused_until_the_human_leaves_them_behind() {
    let stage = StageWithUnfinishedWork::new();
    let mut client = client_with_the_project(&stage.stage).await;
    let abandoned = stage.task_abandoned_half_way(&mut client).await;
    let copy = stage.directory_of_the_copy_of(1);
    let events_before = stage.stage.events().len();

    write(&copy.join("library/main.c"), "library\n");
    git(&copy.join("library"), &["init", "--quiet"]);
    git(&copy.join("library"), &["add", "--all"]);
    git(
        &copy.join("library"),
        &["commit", "--quiet", "--message", "Start the library"],
    );
    let with_a_repository_inside = stage.refusal_to_reopen(&abandoned);
    fs::remove_dir_all(copy.join("library")).unwrap();
    git(&copy, &["switch", "--quiet", "--create", "experiment"]);
    let on_another_branch = stage.refusal_to_reopen(&abandoned);
    let events_after_the_refusals = stage.stage.events().len();
    let copy_after_the_refusals = copy.join("notes.txt").exists();
    let next_task = reopened_with(&mut client, &abandoned, true).await;
    let events = stage.stage.events_with(2, "copy_created");

    let way_out = "Put the working copy right or confirm that its changes may be left behind";
    assert_eq!(
        with_a_repository_inside,
        format!(
            "the files of task web/1 cannot be carried over to a new one: \
             library in the working copy is a git repository of its own, \
             its files are not saved together with the copy. {way_out}"
        )
    );
    assert_eq!(
        on_another_branch,
        format!(
            "the files of task web/1 cannot be carried over to a new one: \
             the working copy stands on branch experiment and not on its own, {BRANCH}. {way_out}"
        )
    );
    assert_eq!(events_after_the_refusals, events_before);
    assert!(copy_after_the_refusals);
    let (_, continued_task) = continued_by(&events, next_task.task);
    assert_eq!(
        continued_task.saved_work.unwrap().uncommitted,
        UncommittedWork::LeftInTheCheckpoint
    );
    let next_copy = stage.directory_of_the_copy_of(next_task.task);
    assert_eq!(
        git(&next_copy, &["symbolic-ref", "--short", "HEAD"]),
        BRANCH
    );
    assert!(!next_copy.join("notes.txt").exists());
}

#[tokio::test]
async fn files_changed_after_the_reopening_keep_the_copy_and_go_on_with_the_next_reopening() {
    let stage = StageWithUnfinishedWork::new();
    let repository = stage.stage.repository();
    let mut client = client_with_the_project(&stage.stage).await;
    let abandoned = stage.task_abandoned_half_way(&mut client).await;
    let old_copy = stage.directory_of_the_copy_of(1);
    let old_copy_as_text = old_copy.to_str().unwrap();
    git(&repository, &["worktree", "lock", old_copy_as_text]);
    let second = reopened(&mut client, &abandoned).await;
    stage.stage.events_with_attention(1, "copy_setup_failed");
    git(&repository, &["worktree", "unlock", old_copy_as_text]);
    write(&old_copy.join("notes.txt"), "notes of the human\n");

    let locked = only_attention_item(&mut client).await;
    soon(client.answer_attention(
        &second,
        locked.number,
        ChosenAnswer::Option("retry".to_owned()),
    ))
    .await
    .unwrap();
    let events = stage.stage.events_with_attention(2, "copy_setup_failed");
    let changed = only_attention_item(&mut client).await;
    let notes_after_the_failure = fs::read_to_string(old_copy.join("notes.txt")).unwrap();
    soon(client.abandon_task(&second)).await.unwrap();
    stage.stage.events_with(5, "copy_script_finished");
    add_remark(&mut client, &second).await;
    let third = reopened(&mut client, &second).await;
    stage.stage.events_with_attention(1, "gate_protection");
    accept_the_only_question(&mut client, &third).await;
    let events_to_the_end = stage.stage.events_with(3, "task_closed");

    let (_, second_continues) = continued_by(&events, 2);
    assert_eq!(
        changed.output,
        Some(format!(
            "the working copy of the earlier task could not be removed: \
             the working copy of task 1 has changed since it was saved in {}",
            second_continues.saved_work.unwrap().checkpoint
        ))
    );
    assert_eq!(notes_after_the_failure, "notes of the human\n");
    let (creation, third_continues) = continued_by(&events_to_the_end, 3);
    assert_eq!(
        (third_continues.task, third_continues.copy_of_task),
        (2, Some(1))
    );
    assert_eq!(
        third_continues.saved_work.unwrap().checkpoint,
        format!("refs/checkpoints/1/before-reopening-{creation}")
    );
    assert_eq!(
        third_continues.accepted_work,
        second_continues.accepted_work
    );
    assert_eq!(stage.file_of_the_branch("notes.txt"), "notes of the human");
    assert_eq!(tasks_with_a_removed_copy(&events_to_the_end), [Some(1)]);
    assert!(!old_copy.exists());
}

#[tokio::test]
async fn files_laid_out_before_a_restart_reach_the_agent_after_it() {
    let mut stage = StageWithUnfinishedWork::new();
    let mut client = client_with_the_project(&stage.stage).await;
    let abandoned = stage.task_abandoned_half_way(&mut client).await;
    stage.let_the_setup_wait_for_a_file();
    let next_task = reopened(&mut client, &abandoned).await;
    let next_copy = stage.directory_of_the_copy_of(next_task.task);
    wait_until("the layout of the files", || {
        next_copy.join("notes.txt").exists()
    });

    stage.stage.kill_daemon();
    fs::remove_file(next_copy.join("notes.txt")).unwrap();
    write(&next_copy.join("feature.txt"), "half wri");
    write(&stage.file_that_ends_the_setup(), "");
    stage.stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage.stage).await;
    stage.stage.events_with_attention(1, "gate_protection");
    let question = accept_the_only_question(&mut client, &next_task).await;
    let events = stage.stage.events_with(2, "task_closed");

    assert_eq!(
        question,
        "Protected files changed: tests/login.txt. Accept this and pass step `implement`?"
    );
    assert_eq!(checks_before_the_first_turn_of(&events, 2), []);
    assert_eq!(tasks_with_a_removed_copy(&events), [Some(1)]);
    for (file, contents) in UNFINISHED_FILES {
        assert_eq!(stage.file_of_the_branch(file), contents.trim_end());
    }
}

#[tokio::test]
async fn takeover_abandoned_right_before_a_stop_of_the_daemon_loses_neither_files_nor_records() {
    for own_copy_is_left in [true, false] {
        let mut stage = StageWithUnfinishedWork::new();
        let mut client = client_with_the_project(&stage.stage).await;
        let first = stage.task_abandoned_half_way(&mut client).await;
        stage.let_the_setup_wait_for_a_file();
        let second = reopened(&mut client, &first).await;
        let second_copy = stage.directory_of_the_copy_of(second.task);
        wait_until("the layout of the files", || {
            second_copy.join("notes.txt").exists()
        });
        stage.stage.kill_daemon();
        write(&stage.file_that_ends_the_setup(), "");
        stage.write_the_end_of_an_abandoned_task(second.task);
        if own_copy_is_left {
            fs::remove_file(second_copy.join("notes.txt")).unwrap();
        } else {
            git(
                &stage.stage.repository(),
                &[
                    "worktree",
                    "remove",
                    "--force",
                    second_copy.to_str().unwrap(),
                ],
            );
        }

        stage.stage.start_daemon_again();
        let mut client = client_after_a_restart(&stage.stage).await;
        let shown_first = soon(client.show_task(&first)).await.unwrap();
        stage.let_the_setup(&[]);
        add_remark(&mut client, &second).await;
        let third = reopened(&mut client, &second).await;
        let events = stage.stage.events_with(2, "copy_created");

        assert_eq!(shown_first.copy, None, "copy left: {own_copy_is_left}");
        assert_eq!(tasks_with_a_removed_copy(&events), [Some(1)]);
        let (_, continued_task) = continued_by(&events, third.task);
        assert_eq!(
            (continued_task.task, continued_task.copy_of_task),
            (2, None)
        );
        assert_eq!(
            continued_task.saved_work.unwrap().uncommitted,
            UncommittedWork::CarriedOver
        );
        stage.stage.events_with_attention(1, "gate_protection");
        for (file, contents) in UNFINISHED_FILES {
            assert_eq!(stage.file_of_the_branch(file), contents.trim_end());
        }
    }
}

#[tokio::test]
async fn branch_of_an_abandoned_task_goes_on_only_by_the_reopening_of_that_task() {
    let stage = StageWithUnfinishedWork::new();
    let mut client = client_with_the_project(&stage.stage).await;
    let abandoned = stage.task_abandoned_half_way(&mut client).await;

    let beside_the_copy =
        refusal_of(soon(client.create_task(PROJECT, "feature", TASK_TITLE, Some(BRANCH))).await);
    let next_task = reopened(&mut client, &abandoned).await;
    stage.stage.events_with_attention(1, "gate_protection");
    accept_the_only_question(&mut client, &next_task).await;
    stage.stage.events_with(4, "copy_script_finished");
    soon(client.remove_copy(&next_task, false)).await.unwrap();
    let after_the_done_one = created_task_on(&mut client, "feature", Some(BRANCH)).await;

    assert_eq!(
        beside_the_copy,
        format!(
            "the last task on branch {BRANCH}, web/1, was abandoned, its changes were never \
             accepted: reopen task web/1, a task created anew would take them for accepted ones"
        )
    );
    assert_eq!(after_the_done_one.task, 3);
}

#[tokio::test]
async fn files_that_would_undo_a_later_commit_of_the_branch_are_left_in_a_checkpoint() {
    let stage = StageWithUnfinishedWork::new();
    let repository = stage.stage.repository();
    let own_directory = stage.stage.root().join("own-copy");
    let own_directory_as_text = own_directory.to_str().unwrap();
    let mut client = client_with_the_project(&stage.stage).await;
    let abandoned = stage.task_abandoned_half_way(&mut client).await;
    let old_copy = stage.directory_of_the_copy_of(1);
    let old_copy_as_text = old_copy.to_str().unwrap();
    git(&repository, &["worktree", "lock", old_copy_as_text]);
    let second = reopened(&mut client, &abandoned).await;
    stage.stage.events_with_attention(1, "copy_setup_failed");
    git(&repository, &["worktree", "unlock", old_copy_as_text]);
    git(
        &repository,
        &["worktree", "remove", "--force", old_copy_as_text],
    );
    git(
        &repository,
        &["worktree", "add", "--quiet", own_directory_as_text, BRANCH],
    );
    write(&own_directory.join("feature.txt"), "cursor of the human\n");
    git(
        &own_directory,
        &["commit", "--quiet", "--all", "--message", "Fix the cursor"],
    );
    git(&repository, &["worktree", "remove", own_directory_as_text]);

    let locked = only_attention_item(&mut client).await;
    soon(client.answer_attention(
        &second,
        locked.number,
        ChosenAnswer::Option("retry".to_owned()),
    ))
    .await
    .unwrap();
    let events = stage.stage.events_with_attention(2, "copy_setup_failed");
    let moved_on = only_attention_item(&mut client).await;
    soon(client.abandon_task(&second)).await.unwrap();
    stage.stage.events_with(5, "copy_script_finished");
    add_remark(&mut client, &second).await;
    let refusal = stage.refusal_to_reopen(&second);
    let third = reopened_with(&mut client, &second, true).await;
    let events_to_the_end = stage.stage.events_with(2, "copy_created");

    let (_, second_continues) = continued_by(&events, 2);
    let obstacle = format!(
        "the branch no longer ends with the commit under {}: \
         the files saved there would undo what the branch got since",
        second_continues.saved_work.unwrap().checkpoint
    );
    assert_eq!(
        moved_on.output,
        Some(format!("the working copy could not be created: {obstacle}"))
    );
    assert_eq!(
        refusal,
        format!(
            "the files of task web/2 cannot be carried over to a new one: {obstacle}. \
             Put the working copy right or confirm that its changes may be left behind"
        )
    );
    let (_, third_continues) = continued_by(&events_to_the_end, third.task);
    let saved_work = third_continues.saved_work.unwrap();
    assert_eq!(saved_work.uncommitted, UncommittedWork::LeftInTheCheckpoint);
    for (file, contents) in UNFINISHED_FILES {
        assert_eq!(
            stage.file_in(&saved_work.checkpoint, file),
            contents.trim_end()
        );
    }
    let next_copy = stage.directory_of_the_copy_of(third.task);
    assert_eq!(
        fs::read_to_string(next_copy.join("feature.txt")).unwrap(),
        "cursor of the human\n"
    );
    assert!(!next_copy.join("notes.txt").exists());
}

async fn assert_the_human_can_leave_behind_a_copy(
    spoil_the_copy: impl Fn(&StageWithUnfinishedWork, &Path),
    obstacle: &str,
) {
    let stage = StageWithUnfinishedWork::new();
    let mut client = client_with_the_project(&stage.stage).await;
    let abandoned = stage.task_abandoned_half_way(&mut client).await;
    let old_copy = stage.directory_of_the_copy_of(1);
    spoil_the_copy(&stage, &old_copy);

    let refusal = stage.refusal_to_reopen(&abandoned);
    let next_task = reopened_with(&mut client, &abandoned, true).await;
    let events = stage.stage.events_with(2, "copy_created");

    assert!(refusal.contains(obstacle), "{refusal}");
    assert!(
        refusal.ends_with("confirm that its changes may be left behind"),
        "{refusal}"
    );
    let (_, continued_task) = continued_by(&events, next_task.task);
    let saved_work = continued_task.saved_work.unwrap();
    assert_eq!(saved_work.uncommitted, UncommittedWork::LeftInTheCheckpoint);
    for (file, contents) in UNFINISHED_FILES {
        assert_eq!(
            stage.file_in(&saved_work.checkpoint, file),
            contents.trim_end()
        );
    }
    let next_copy = stage.directory_of_the_copy_of(next_task.task);
    assert_eq!(
        git(&next_copy, &["symbolic-ref", "--short", "HEAD"]),
        BRANCH
    );
    assert!(!next_copy.join("notes.txt").exists());
    assert!(!old_copy.exists());
}

#[tokio::test]
async fn copy_with_a_repository_inside_can_be_left_behind() {
    assert_the_human_can_leave_behind_a_copy(
        |_, copy| {
            let library = copy.join("library");
            write(&library.join("main.c"), "library\n");
            git(&library, &["init", "--quiet"]);
            git(&library, &["add", "--all"]);
            git(&library, &["commit", "--quiet", "--message", "Start"]);
        },
        "library in the working copy is a git repository of its own",
    )
    .await;
}

#[tokio::test]
async fn copy_with_a_repository_without_commits_inside_can_be_left_behind() {
    assert_the_human_can_leave_behind_a_copy(
        |_, copy| {
            let library = copy.join("library");
            write(&library.join("main.c"), "library\n");
            git(&library, &["init", "--quiet"]);
        },
        "library in the working copy is a git repository of its own",
    )
    .await;
}

#[tokio::test]
async fn copy_on_no_branch_can_be_left_behind() {
    assert_the_human_can_leave_behind_a_copy(
        |_, copy| {
            git(copy, &["switch", "--quiet", "--detach"]);
        },
        "the working copy stands on no branch",
    )
    .await;
}

#[tokio::test]
async fn copy_in_the_middle_of_a_merge_can_be_left_behind() {
    assert_the_human_can_leave_behind_a_copy(
        |stage, copy| {
            stage.stage.commit_into_repository("feed.txt", "feed\n");
            git(
                copy,
                &["merge", "--quiet", "--no-commit", "--no-ff", "main"],
            );
        },
        "the working copy is in the middle of `git merge`",
    )
    .await;
}
