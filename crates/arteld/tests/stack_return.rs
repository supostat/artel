mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;
use std::path::PathBuf;

use artel_proto::{
    AttentionReason, CheckKind, ChosenAnswer, Event, EventKind, ListedAttention, MessageDelivery,
    OperatorClient, ReasonToLeaveTheStack, Restoration, RestorePoint, StackFate, StackMoment,
    TaskAddress,
};
use daemon_stage::{git, write};
use task_client::{
    accept_the_changed_files, client_after_a_restart, client_with_the_project, created_task,
    only_attention_item, refusal_of, soon,
};
use task_stage::{
    PROJECT, TaskStage, attentions_raised, events_named, name_of, names_of, process_is_alive,
    wait_until,
};

const STEP_WITH_A_RED_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Write the notes."
gate = ["test -f done.txt"]
base_gate = false
"#;

const AT_THE_START_OF_THE_STEP: &str = "at the start of the step\n";
const AFTER_THE_WORK: &str = "after the work\n";
const BEFORE_THE_SECOND_TURN: RestorePoint = RestorePoint::BeforeTurn(2);

const GIT_THAT_WAITS_AFTER_THE_FILES_ARE_RETURNED: &str = r#"stage=$(dirname "$(dirname "$0")")
PATH=${PATH#*:}
export PATH
git "$@" || exit
case "$*" in
  *"reset --quiet --mixed refs/checkpoints/1/2^")
    touch "$stage/files-are-returned"
    until test -f "$stage/git-may-pass"; do sleep 0.05; done
    ;;
esac
"#;

const GIT_THAT_WAITS_BEFORE_THE_FILES_ARE_RETURNED: &str = r#"stage=$(dirname "$(dirname "$0")")
PATH=${PATH#*:}
export PATH
case "$*" in
  *"read-tree --reset -u refs/checkpoints/1/2")
    touch "$stage/git-waits"
    until test -f "$stage/git-may-pass"; do sleep 0.05; done
    ;;
esac
exec git "$@"
"#;

const GIT_THAT_WAITS_AND_THEN_REFUSES: &str = r#"stage=$(dirname "$(dirname "$0")")
PATH=${PATH#*:}
export PATH
case "$*" in
  *"read-tree --reset -u refs/checkpoints/1/2")
    touch "$stage/git-waits"
    until test -f "$stage/git-may-pass"; do sleep 0.05; done
    exit 128
    ;;
esac
exec git "$@"
"#;

const GIT_THAT_REFUSES_TO_RETURN_THE_FILES: &str = r#"stage=$(dirname "$(dirname "$0")")
PATH=${PATH#*:}
export PATH
case "$*" in
  *"read-tree --reset -u refs/checkpoints/1/2")
    test -f "$stage/git-may-pass" || { echo "fatal: the disk is full" >&2; exit 128; }
    ;;
esac
exec git "$@"
"#;

struct StackStage {
    stage: TaskStage,
}

impl StackStage {
    fn new() -> Self {
        let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "committed-work");
        stage.write_workflow("feature", STEP_WITH_A_RED_GATE);
        let stack_stage = Self { stage };
        stack_stage.write_the_stack(AT_THE_START_OF_THE_STEP);
        stack_stage.keep_the_stack();
        stack_stage
    }

    fn keep_the_stack(&self) {
        self.keep_the_stack_by(&[&self.save()], &[&self.bring_back()]);
    }

    fn keep_the_stack_by(&self, snapshot: &[&str], restore: &[&str]) {
        self.stage.write_project_config(&format!(
            "[worktree]\nsnapshot = {snapshot:?}\nrestore = {restore:?}\n"
        ));
    }

    async fn keep_the_stack_from_now_on_by(
        &self,
        client: &mut OperatorClient,
        snapshot: &[&str],
        restore: &[&str],
    ) {
        self.keep_the_stack_by(snapshot, restore);
        accept_the_changed_files(client).await;
    }

    fn save(&self) -> String {
        format!(
            "cp '{}' \"$ARTEL_STACK_STATE/dump\"",
            self.stack().display()
        )
    }

    fn bring_back(&self) -> String {
        format!(
            "cp \"$ARTEL_STACK_STATE/dump\" '{}'",
            self.stack().display()
        )
    }

    fn passes_only_with_the_marker(&self) -> String {
        format!(
            "echo no database; test -f '{}'",
            self.commands_may_pass().display()
        )
    }

    fn hangs_without_the_marker(&self) -> String {
        format!(
            "test -f '{}' || bash -c 'set -m; sleep 300 & echo $$ $! > {}; wait'",
            self.commands_may_pass().display(),
            self.pid_file().display()
        )
    }

    fn stack(&self) -> PathBuf {
        self.stage.root().join("stack")
    }

    fn write_the_stack(&self, state: &str) {
        write(&self.stack(), state);
    }

    fn stack_now(&self) -> String {
        fs::read_to_string(self.stack()).unwrap()
    }

    fn notes_now(&self) -> String {
        fs::read_to_string(self.stage.copy_directory().join("notes.txt")).unwrap()
    }

    fn commands_may_pass(&self) -> PathBuf {
        self.stage.root().join("commands-may-pass")
    }

    fn git_may_pass(&self) -> PathBuf {
        self.stage.root().join("git-may-pass")
    }

    fn pid_file(&self) -> PathBuf {
        self.stage.root().join("commands.pids")
    }

    fn state_saved_at(&self, number: u64) -> PathBuf {
        self.stage
            .stage
            .data_directory()
            .join("projects")
            .join(PROJECT)
            .join("worktrees/.stack/1")
            .join(format!("{PROJECT}-1-{number}"))
    }

    fn state_kept_at(&self, number: u64) -> String {
        fs::read_to_string(self.state_saved_at(number).join("dump")).unwrap()
    }

    fn notes_kept_before(&self, restore: u64) -> String {
        git(
            &self.stage.repository(),
            &[
                "show",
                &format!("refs/checkpoints/1/before-restore-{restore}:notes.txt"),
            ],
        )
    }

    async fn task_after_its_second_turn(&self) -> (OperatorClient, TaskAddress) {
        let mut client = client_with_the_project(&self.stage).await;
        let task = created_task(&mut client, "feature").await;
        self.stage.events_with_attention(1, "no_ready_signal");
        soon(client.signal_ready(&task)).await.unwrap();
        self.stage.events_with_attention(2, "no_ready_signal");
        self.write_the_stack(AFTER_THE_WORK);
        (client, task)
    }

    fn events_after_results(&self, check: CheckKind, count: usize) -> Vec<Event> {
        self.stage
            .events_when("the list of the stack to end", |events| {
                results_of(events, check).len() == count
            })
    }

    fn processes_of_the_hanging_command(&self) -> Vec<u32> {
        let pid_file = self.pid_file();
        wait_until("the command to start its child", || {
            fs::read_to_string(&pid_file).is_ok_and(|written| written.ends_with('\n'))
        });
        self.stage
            .wait_until_the_journal_holds_the_start_of(&pid_file.display().to_string());
        fs::read_to_string(&pid_file)
            .unwrap()
            .split_whitespace()
            .map(|pid| pid.parse().unwrap())
            .collect()
    }
}

fn results_of(events: &[Event], awaited: CheckKind) -> Vec<(bool, Option<&str>)> {
    events
        .iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::CheckFinished { check, passed } if check == awaited => {
                Some((passed, event.occurrence.step.as_deref()))
            }
            _ => None,
        })
        .collect()
}

fn commands_of(events: &[Event], awaited: CheckKind) -> Vec<(&str, Option<i32>, bool)> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::CheckCommandFinished {
                check,
                command,
                exit_code,
                timed_out,
                ..
            } if *check == awaited => Some((command.as_str(), *exit_code, *timed_out)),
            _ => None,
        })
        .collect()
}

fn points_saved_before_a_restore(events: &[Event]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::CheckpointSaved { reference, .. }
                if reference.contains("before-restore") =>
            {
                Some(reference.as_str())
            }
            _ => None,
        })
        .collect()
}

fn names_since(events: &[Event], first: u64) -> Vec<String> {
    let first_position = events
        .iter()
        .position(|event| event.sequence_number == first)
        .unwrap();
    names_of(&events[first_position..])
}

fn options_of(item: &ListedAttention) -> Vec<&str> {
    item.options
        .iter()
        .map(|option| option.id.as_str())
        .collect()
}

fn wait_for_the_end_of(processes: &[u32]) {
    wait_until("the processes of the command to end", || {
        !processes.iter().any(|pid| process_is_alive(*pid))
    });
}

async fn restored(
    client: &mut OperatorClient,
    task: &TaskAddress,
    point: RestorePoint,
) -> Restoration {
    soon(client.restore_task(task, point)).await.unwrap()
}

async fn item_about(client: &mut OperatorClient, reason: AttentionReason) -> ListedAttention {
    soon(client.list_attention())
        .await
        .unwrap()
        .into_iter()
        .find(|item| item.reason == reason)
        .unwrap()
}

async fn answer_about(
    client: &mut OperatorClient,
    task: &TaskAddress,
    reason: AttentionReason,
    option: &str,
) {
    let item = item_about(client, reason).await;
    let answer = ChosenAnswer::Option(option.to_owned());
    soon(client.answer_attention(task, item.number, answer))
        .await
        .unwrap();
}

#[tokio::test]
async fn restore_returns_the_files_and_the_stack_and_the_point_before_it_gives_both_back() {
    let work = StackStage::new();
    let (mut client, task) = work.task_after_its_second_turn().await;
    let statistics_before = soon(client.gate_statistics(None)).await.unwrap();

    let restoration = restored(&mut client, &task, BEFORE_THE_SECOND_TURN).await;
    let events = work.events_after_results(CheckKind::StackRestore, 1);

    let number = events_named(&events, "restore_requested")[0].sequence_number;
    assert_eq!(
        restoration,
        Restoration {
            restored: "refs/checkpoints/1/2".to_owned(),
            saved_before_the_restore: format!("refs/checkpoints/1/before-restore-{number}"),
            saving_event: number,
            stack: Some(StackFate::Returning {
                to: StackMoment::StartOfStep("implement".to_owned()),
            }),
        }
    );
    assert_eq!(
        names_since(&events, number),
        [
            "restore_requested",
            "check_command_started",
            "check_command_finished",
            "check_finished",
            "checkpoint_saved",
            "checkpoint_restored",
            "check_command_started",
            "check_command_finished",
            "check_finished",
        ]
    );
    assert_eq!(
        results_of(&events, CheckKind::StackRestore),
        [(true, Some("implement"))]
    );
    assert_eq!(work.notes_now(), "first\n");
    assert_eq!(work.stack_now(), AT_THE_START_OF_THE_STEP);
    assert_eq!(work.state_kept_at(number), AFTER_THE_WORK);

    let back = restored(&mut client, &task, RestorePoint::BeforeRestore(number)).await;
    work.events_after_results(CheckKind::StackRestore, 2);

    assert_eq!(
        back.stack,
        Some(StackFate::Returning {
            to: StackMoment::BeforeRestore(number),
        })
    );
    assert_eq!(work.notes_now(), "second\n");
    assert_eq!(work.stack_now(), AFTER_THE_WORK);
    assert_eq!(
        soon(client.gate_statistics(None)).await.unwrap(),
        statistics_before
    );
    assert_eq!(
        only_attention_item(&mut client).await.reason,
        AttentionReason::NoReadySignal
    );
}

#[tokio::test]
async fn restore_that_cannot_begin_is_refused_before_it_is_requested() {
    let work = StackStage::new();
    let (mut client, task) = work.task_after_its_second_turn().await;
    let copy = work.stage.copy_directory();
    let repository = work.stage.repository();
    let events_before = work.stage.events_of_the_task();

    let without_a_turn =
        refusal_of(soon(client.restore_task(&task, RestorePoint::BeforeTurn(9))).await);
    git(&copy, &["switch", "--quiet", "--create", "side"]);
    git(&repository, &["switch", "--quiet", "task/1-add-the-cursor"]);
    let with_the_branch_elsewhere =
        refusal_of(soon(client.restore_task(&task, BEFORE_THE_SECOND_TURN)).await);
    git(&repository, &["update-ref", "-d", "refs/checkpoints/1/2"]);
    let without_the_point =
        refusal_of(soon(client.restore_task(&task, BEFORE_THE_SECOND_TURN)).await);
    git(
        &repository,
        &["worktree", "remove", "--force", copy.to_str().unwrap()],
    );
    let without_the_copy =
        refusal_of(soon(client.restore_task(&task, RestorePoint::BeforeTurn(1))).await);
    let events_after = work.stage.events_of_the_task();
    soon(client.abandon_task(&task)).await.unwrap();
    let when_closed = refusal_of(soon(client.restore_task(&task, BEFORE_THE_SECOND_TURN)).await);

    assert_eq!(
        without_a_turn,
        "checkpoint refs/checkpoints/1/9 does not exist"
    );
    assert!(
        with_the_branch_elsewhere.contains("task/1-add-the-cursor"),
        "{with_the_branch_elsewhere}"
    );
    assert_eq!(
        without_the_point,
        "checkpoint refs/checkpoints/1/2 does not exist"
    );
    assert!(
        without_the_copy.contains("no working copy"),
        "{without_the_copy}"
    );
    assert_eq!(when_closed, "task 1 is closed");
    assert_eq!(events_after, events_before);
    assert_eq!(work.stack_now(), AFTER_THE_WORK);
}

#[tokio::test]
async fn failed_saving_before_the_restore_leaves_everything_until_the_human_answers() {
    let work = StackStage::new();
    let (mut client, task) = work.task_after_its_second_turn().await;
    let failing_command = work.passes_only_with_the_marker();
    work.keep_the_stack_from_now_on_by(
        &mut client,
        &[&failing_command, &work.save()],
        &[&work.bring_back()],
    )
    .await;

    restored(&mut client, &task, BEFORE_THE_SECOND_TURN).await;
    work.stage.events_with_attention(1, "restore_held");
    let item = item_about(&mut client, AttentionReason::RestoreHeld).await;
    answer_about(&mut client, &task, AttentionReason::RestoreHeld, "cancel").await;
    let events_of_the_cancelled = work.stage.events_with(1, "restore_cancelled");

    assert_eq!(options_of(&item), ["retry", "continue", "cancel"]);
    assert_eq!(item.output.as_deref(), Some("no database"));
    assert_eq!(work.notes_now(), "second\n");
    assert_eq!(work.stack_now(), AFTER_THE_WORK);
    assert!(points_saved_before_a_restore(&events_of_the_cancelled).is_empty());

    let restoration = restored(&mut client, &task, BEFORE_THE_SECOND_TURN).await;
    work.stage.events_with_attention(2, "restore_held");
    answer_about(&mut client, &task, AttentionReason::RestoreHeld, "continue").await;
    work.events_after_results(CheckKind::StackRestore, 1);

    assert_eq!(work.notes_now(), "first\n");
    assert_eq!(work.stack_now(), AT_THE_START_OF_THE_STEP);
    let to_the_unsaved_stack = restored(
        &mut client,
        &task,
        RestorePoint::BeforeRestore(restoration.saving_event),
    )
    .await;
    assert_eq!(
        to_the_unsaved_stack.stack,
        Some(StackFate::LeftAsItWas {
            reason: ReasonToLeaveTheStack::NotSavedForThePoint,
        })
    );
    assert_eq!(work.notes_now(), "second\n");
    assert_eq!(work.stack_now(), AT_THE_START_OF_THE_STEP);
}

#[tokio::test]
async fn refusal_of_git_names_the_point_with_the_previous_files_and_a_repeated_return_keeps_it() {
    let work = StackStage::new();
    let (mut client, task) = work.task_after_its_second_turn().await;
    work.stage
        .stage
        .write_program("git", GIT_THAT_REFUSES_TO_RETURN_THE_FILES);

    let restoration = restored(&mut client, &task, BEFORE_THE_SECOND_TURN).await;
    work.stage.events_with_attention(1, "restore_held");
    let item = item_about(&mut client, AttentionReason::RestoreHeld).await;
    let point_before = git(
        &work.stage.repository(),
        &["rev-parse", &restoration.saved_before_the_restore],
    );
    write(&work.stage.copy_directory().join("notes.txt"), "half\n");
    write(&work.git_may_pass(), "");
    answer_about(&mut client, &task, AttentionReason::RestoreHeld, "retry").await;
    let events = work.events_after_results(CheckKind::StackRestore, 1);

    assert_eq!(options_of(&item), ["retry", "cancel"]);
    assert!(
        item.question
            .contains(&restoration.saved_before_the_restore),
        "{}",
        item.question
    );
    let output = item.output.unwrap();
    assert!(output.contains("the disk is full"), "{output}");
    assert_eq!(
        points_saved_before_a_restore(&events),
        [restoration.saved_before_the_restore.as_str()]
    );
    assert_eq!(
        git(
            &work.stage.repository(),
            &["rev-parse", &restoration.saved_before_the_restore],
        ),
        point_before
    );
    assert_eq!(work.notes_kept_before(restoration.saving_event), "second");
    assert_eq!(work.notes_now(), "first\n");
    assert_eq!(work.stack_now(), AT_THE_START_OF_THE_STEP);
}

#[tokio::test]
async fn stop_while_the_stack_is_being_saved_cancels_the_restore_at_once() {
    let work = StackStage::new();
    let (mut client, task) = work.task_after_its_second_turn().await;
    work.keep_the_stack_from_now_on_by(
        &mut client,
        &[&work.hangs_without_the_marker()],
        &[&work.bring_back()],
    )
    .await;

    restored(&mut client, &task, BEFORE_THE_SECOND_TURN).await;
    let processes = work.processes_of_the_hanging_command();
    soon(client.stop_task(&task)).await.unwrap();
    let events = work.events_after_results(CheckKind::StackSnapshot, 2);

    wait_for_the_end_of(&processes);
    assert_eq!(events_named(&events, "restore_cancelled").len(), 1);
    assert_eq!(
        results_of(&events, CheckKind::StackSnapshot),
        [(true, Some("implement")), (false, None)]
    );
    assert_eq!(
        only_attention_item(&mut client).await.reason,
        AttentionReason::NoReadySignal
    );
    assert_eq!(work.notes_now(), "second\n");
    assert_eq!(work.stack_now(), AFTER_THE_WORK);
}

#[tokio::test]
async fn failed_return_of_the_stack_waits_for_the_human_and_is_repeated_whole() {
    let work = StackStage::new();
    let (mut client, task) = work.task_after_its_second_turn().await;
    let failing_command = work.passes_only_with_the_marker();
    work.keep_the_stack_from_now_on_by(
        &mut client,
        &[&work.save()],
        &[&work.bring_back(), &failing_command, "true"],
    )
    .await;

    restored(&mut client, &task, BEFORE_THE_SECOND_TURN).await;
    work.stage.events_with_attention(1, "stack_restore_failed");
    let item = item_about(&mut client, AttentionReason::StackRestoreFailed).await;
    let refusal = refusal_of(soon(client.signal_ready(&task)).await);
    write(&work.commands_may_pass(), "");
    answer_about(
        &mut client,
        &task,
        AttentionReason::StackRestoreFailed,
        "retry",
    )
    .await;
    let events = work.events_after_results(CheckKind::StackRestore, 2);

    assert_eq!(options_of(&item), ["retry", "continue", "abandon"]);
    assert_eq!(item.output.as_deref(), Some("no database"));
    assert!(!refusal.is_empty());
    assert_eq!(
        commands_of(&events, CheckKind::StackRestore),
        [
            (work.bring_back().as_str(), Some(0), false),
            (failing_command.as_str(), Some(1), false),
            (work.bring_back().as_str(), Some(0), false),
            (failing_command.as_str(), Some(0), false),
            ("true", Some(0), false),
        ]
    );
    assert_eq!(events_named(&events, "checkpoint_restored").len(), 1);
    assert_eq!(
        only_attention_item(&mut client).await.reason,
        AttentionReason::NoReadySignal
    );
}

#[tokio::test]
async fn return_of_the_stack_over_its_limit_or_stopped_leaves_no_process_behind() {
    let work = StackStage::new();
    let (mut client, task) = work.task_after_its_second_turn().await;
    let hanging_command = work.hangs_without_the_marker();
    work.stage.write_project_config(&format!(
        "[worktree]\nsnapshot = {:?}\nrestore = {:?}\ntimeout = \"2s\"\n",
        [work.save()],
        [&hanging_command]
    ));
    accept_the_changed_files(&mut client).await;

    restored(&mut client, &task, BEFORE_THE_SECOND_TURN).await;
    let processes_over_the_limit = work.processes_of_the_hanging_command();
    let events = work.stage.events_with_attention(1, "stack_restore_failed");
    wait_for_the_end_of(&processes_over_the_limit);
    fs::remove_file(work.pid_file()).unwrap();
    work.keep_the_stack_from_now_on_by(&mut client, &[&work.save()], &[&hanging_command])
        .await;
    answer_about(
        &mut client,
        &task,
        AttentionReason::StackRestoreFailed,
        "retry",
    )
    .await;
    let stopped_processes = work.processes_of_the_hanging_command();
    let refusal_of_another_restore =
        refusal_of(soon(client.restore_task(&task, BEFORE_THE_SECOND_TURN)).await);
    soon(client.stop_task(&task)).await.unwrap();
    let events_after_the_stop = work.events_after_results(CheckKind::StackRestore, 2);
    wait_for_the_end_of(&stopped_processes);
    let item = item_about(&mut client, AttentionReason::StackRestoreFailed).await;
    answer_about(
        &mut client,
        &task,
        AttentionReason::StackRestoreFailed,
        "continue",
    )
    .await;

    assert_eq!(
        commands_of(&events, CheckKind::StackRestore),
        [(hanging_command.as_str(), None, true)]
    );
    assert!(
        refusal_of_another_restore.contains("restore"),
        "{refusal_of_another_restore}"
    );
    assert_eq!(
        results_of(&events_after_the_stop, CheckKind::StackRestore),
        [(false, Some("implement")), (false, None)]
    );
    assert!(
        item.question.contains("the human stopped the commands"),
        "{}",
        item.question
    );
    assert_eq!(
        only_attention_item(&mut client).await.reason,
        AttentionReason::NoReadySignal
    );
    assert_eq!(work.stack_now(), AFTER_THE_WORK);
}

#[tokio::test]
async fn saving_cut_by_a_restart_starts_over_and_the_restore_goes_on() {
    let mut work = StackStage::new();
    let (mut client, task) = work.task_after_its_second_turn().await;
    work.keep_the_stack_from_now_on_by(
        &mut client,
        &[&work.save(), &work.hangs_without_the_marker()],
        &[&work.bring_back()],
    )
    .await;
    let restoration = restored(&mut client, &task, BEFORE_THE_SECOND_TURN).await;
    let processes = work.processes_of_the_hanging_command();
    drop(client);

    work.stage.kill_daemon();
    write(&work.commands_may_pass(), "");
    let state = work.state_saved_at(restoration.saving_event);
    write(&state.join("rest"), "");
    work.stage.start_daemon_again();
    let events = work.events_after_results(CheckKind::StackRestore, 1);

    wait_for_the_end_of(&processes);
    assert!(!state.join("rest").exists());
    assert_eq!(work.state_kept_at(restoration.saving_event), AFTER_THE_WORK);
    assert_eq!(events_named(&events, "restore_requested").len(), 1);
    assert_eq!(work.notes_now(), "first\n");
    assert_eq!(work.stack_now(), AT_THE_START_OF_THE_STEP);
}

#[tokio::test]
async fn files_returned_but_not_written_into_the_journal_do_not_replace_the_previous_ones() {
    let mut work = StackStage::new();
    let (mut client, task) = work.task_after_its_second_turn().await;
    work.stage
        .stage
        .write_program("git", GIT_THAT_WAITS_AFTER_THE_FILES_ARE_RETURNED);
    let restoration = restored(&mut client, &task, BEFORE_THE_SECOND_TURN).await;
    let files_are_returned = work.stage.root().join("files-are-returned");
    wait_until("git to return the files", || files_are_returned.exists());
    drop(client);

    work.stage.kill_daemon();
    let events_before_the_restart = work.stage.events_of_the_task();
    let notes_before_the_restart = work.notes_now();
    write(&work.git_may_pass(), "");
    work.stage.start_daemon_again();
    let events = work.events_after_results(CheckKind::StackRestore, 1);

    assert!(events_named(&events_before_the_restart, "checkpoint_restored").is_empty());
    assert_eq!(notes_before_the_restart, "first\n");
    assert_eq!(work.notes_kept_before(restoration.saving_event), "second");
    assert_eq!(
        points_saved_before_a_restore(&events),
        [restoration.saved_before_the_restore.as_str()]
    );
    assert_eq!(events_named(&events, "checkpoint_restored").len(), 1);
    let mut client = client_after_a_restart(&work.stage).await;
    restored(
        &mut client,
        &task,
        RestorePoint::BeforeRestore(restoration.saving_event),
    )
    .await;
    work.events_after_results(CheckKind::StackRestore, 2);
    assert_eq!(work.notes_now(), "second\n");
    assert_eq!(work.stack_now(), AFTER_THE_WORK);
}

#[tokio::test]
async fn return_of_the_stack_cut_by_a_restart_starts_over_without_touching_the_files() {
    let mut work = StackStage::new();
    let (mut client, task) = work.task_after_its_second_turn().await;
    work.keep_the_stack_from_now_on_by(
        &mut client,
        &[&work.save()],
        &[&work.bring_back(), &work.hangs_without_the_marker()],
    )
    .await;
    restored(&mut client, &task, BEFORE_THE_SECOND_TURN).await;
    let processes = work.processes_of_the_hanging_command();
    drop(client);

    work.stage.kill_daemon();
    work.write_the_stack("half returned\n");
    write(&work.commands_may_pass(), "");
    work.stage.start_daemon_again();
    let events = work.events_after_results(CheckKind::StackRestore, 1);

    wait_for_the_end_of(&processes);
    assert_eq!(
        results_of(&events, CheckKind::StackRestore),
        [(true, Some("implement"))]
    );
    assert_eq!(events_named(&events, "checkpoint_restored").len(), 1);
    assert_eq!(work.notes_now(), "first\n");
    assert_eq!(work.stack_now(), AT_THE_START_OF_THE_STEP);
}

#[tokio::test]
async fn new_restore_over_a_stack_that_did_not_return_saves_only_the_files() {
    let work = StackStage::new();
    let (mut client, task) = work.task_after_its_second_turn().await;
    work.keep_the_stack_from_now_on_by(&mut client, &[&work.save()], &["false"])
        .await;
    let first = restored(&mut client, &task, BEFORE_THE_SECOND_TURN).await;
    work.stage.events_with_attention(1, "stack_restore_failed");
    work.keep_the_stack();
    accept_the_changed_files(&mut client).await;

    let second = restored(
        &mut client,
        &task,
        RestorePoint::BeforeRestore(first.saving_event),
    )
    .await;
    let events = work.events_after_results(CheckKind::StackRestore, 2);

    assert_eq!(results_of(&events, CheckKind::StackSnapshot).len(), 2);
    assert!(!work.state_saved_at(second.saving_event).exists());
    assert_eq!(work.notes_kept_before(second.saving_event), "first");
    assert_eq!(work.notes_now(), "second\n");
    assert_eq!(work.stack_now(), AFTER_THE_WORK);
    assert_eq!(
        only_attention_item(&mut client).await.reason,
        AttentionReason::NoReadySignal
    );
}

#[tokio::test]
async fn return_of_the_files_alone_closes_the_question_about_the_stack_and_lets_the_task_go_on() {
    let work = StackStage::new();
    let (mut client, task) = work.task_after_its_second_turn().await;
    work.keep_the_stack_from_now_on_by(&mut client, &["false"], &["false"])
        .await;
    let without_a_saved_stack = restored(&mut client, &task, BEFORE_THE_SECOND_TURN).await;
    work.stage.events_with_attention(1, "restore_held");
    answer_about(&mut client, &task, AttentionReason::RestoreHeld, "continue").await;
    work.stage.events_with_attention(1, "stack_restore_failed");
    let item = item_about(&mut client, AttentionReason::StackRestoreFailed).await;
    soon(client.send_message(&task, "Go on with the notes", MessageDelivery::AfterTurn))
        .await
        .unwrap();
    let turns_before = events_named(&work.stage.events_of_the_task(), "turn_started").len();

    let restoration = restored(
        &mut client,
        &task,
        RestorePoint::BeforeRestore(without_a_saved_stack.saving_event),
    )
    .await;

    assert_eq!(
        restoration.stack,
        Some(StackFate::LeftAsItWas {
            reason: ReasonToLeaveTheStack::NotSavedForThePoint,
        })
    );
    assert_eq!(work.notes_now(), "second\n");
    assert_eq!(turns_before, 2);
    let events = work.stage.events_with(3, "turn_started");
    let position_of_the_return = events
        .iter()
        .rposition(|event| name_of(event) == "checkpoint_restored")
        .unwrap();
    assert_eq!(
        events[position_of_the_return + 1].occurrence.kind,
        EventKind::AttentionResolved {
            raised: item.number,
            choice: None,
            text: None,
        }
    );
}

#[tokio::test]
async fn refusal_of_git_after_the_task_was_abandoned_asks_nothing() {
    let work = StackStage::new();
    let (mut client, task) = work.task_after_its_second_turn().await;
    work.stage
        .stage
        .write_program("git", GIT_THAT_WAITS_AND_THEN_REFUSES);
    restored(&mut client, &task, BEFORE_THE_SECOND_TURN).await;
    let git_waits = work.stage.root().join("git-waits");
    wait_until("git to begin the return of the files", || {
        git_waits.exists()
    });

    soon(client.abandon_task(&task)).await.unwrap();
    write(&work.git_may_pass(), "");
    let events = work.stage.events_with(2, "copy_script_finished");

    assert!(events_named(&events, "checkpoint_restored").is_empty());
    assert!(attentions_raised(&events, "restore_held").is_empty());
    assert_eq!(soon(client.list_attention()).await.unwrap(), []);
}

#[tokio::test]
async fn teardown_of_an_abandoned_task_waits_until_git_has_returned_the_files() {
    let work = StackStage::new();
    let (mut client, task) = work.task_after_its_second_turn().await;
    let notes_at_the_teardown = work.stage.root().join("notes-at-the-teardown");
    work.stage.write_project_config(&format!(
        "[worktree]\nsnapshot = {:?}\nrestore = [\"true\"]\nteardown = [\"cp notes.txt '{}'\"]\n",
        [work.save()],
        notes_at_the_teardown.display()
    ));
    accept_the_changed_files(&mut client).await;
    work.stage
        .stage
        .write_program("git", GIT_THAT_WAITS_BEFORE_THE_FILES_ARE_RETURNED);
    restored(&mut client, &task, BEFORE_THE_SECOND_TURN).await;
    let git_waits = work.stage.root().join("git-waits");
    wait_until("git to begin the return of the files", || {
        git_waits.exists()
    });

    soon(client.abandon_task(&task)).await.unwrap();
    let states_while_git_waits = work.state_saved_at(1).parent().unwrap().exists();
    write(&work.git_may_pass(), "");
    let events = work.stage.events_with(2, "copy_script_finished");

    assert!(states_while_git_waits);
    assert_eq!(
        fs::read_to_string(&notes_at_the_teardown).unwrap(),
        "first\n"
    );
    let returned = events_named(&events, "checkpoint_restored")[0];
    assert_eq!(returned.occurrence.step, None);
    assert!(results_of(&events, CheckKind::StackRestore).is_empty());
    assert!(!work.state_saved_at(1).parent().unwrap().exists());
}
