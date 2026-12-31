mod client_after_a_while;
mod daemon_stage;
mod forged_lines;
mod journal_in_the_past;
mod journal_stage;
mod long_process;
mod readiness_stage;
mod repository_traces;
mod task_client;
mod task_stage;

use std::fs;
use std::path::Path;

use artel_proto::{
    AttentionReason, CheckedCopy, CopyProblem, EventKind, OperatorClient, PlannedRuns,
    ReadinessCancellation, RunLimits, TaskOutcome, UnverifiedJournalReason,
};
use client_after_a_while::client_after_seconds_without_the_daemon;
use daemon_stage::{Place, git, write};
use forged_lines::{
    about_the_project, about_the_step, agent_started, all_at, closed_as, forge,
    save_the_copy_as_if_right_before_its_removal, teardown_that_passed,
    write_into_the_last_file_of_the_journal,
};
use jiff::{SignedDuration, Timestamp};
use journal_in_the_past::turn_the_journals_back_by;
use journal_stage::{
    StageWithAnApproval, accept_the_journal, items_about, question_about_the_journal, the_journal,
};
use long_process::LongProcess;
use readiness_stage::{ReadinessStage, STACK_IN_THE_DAEMON};
use task_client::{
    accept_the_changed_files, client_after_a_restart, client_with_the_project, soon,
};
use task_stage::{PROJECT, TaskStage, events_named, process_is_alive, wait_until};

const HOUR: i64 = 60 * 60;
const DAY: i64 = 24 * HOUR;

const ONE_DAY: &str = "[worktree]\nkeep_days = 1\n";

const LEFT_ALONE: &str =
    "arteld left this folder alone: only an unverified line of the journal names it";

const UNREADABLE: &str =
    "config of the project: field `worktree.teardown` must be a list of strings";

const SOMEBODY_HIDDEN: &str = "somebody the unverified journal of project `web` may hide";

async fn check_cut_by_a_kill(project_config: &str) -> ReadinessStage {
    let mut check = ReadinessStage::new();
    check.tasks.stop_daemon();
    check.start_daemon_with_the_stack();
    check.tasks.write_project_config(project_config);
    check.describe_the_gate(&["hang"]);
    let mut client = client_with_the_project(&check.tasks).await;
    soon(client.check_project(PROJECT)).await.unwrap();
    check.wait_for_the_recorded_start_of("hang");
    check.tasks.kill_daemon();
    check
}

async fn client_after_the_answer(check: &mut ReadinessStage) -> OperatorClient {
    check.start_daemon_with_the_stack();
    let mut client = client_after_a_restart(&check.tasks).await;
    accept_the_journal(&mut client).await;
    client
}

fn notes_about_the_teardown(check: &ReadinessStage) -> Vec<String> {
    check
        .notes()
        .iter()
        .filter(|note| note.contains("teardown"))
        .map(|note| note.split(" of ").next().unwrap().to_owned())
        .collect()
}

fn left(copy: CheckedCopy, directory: &Path, failure: &str) -> CopyProblem {
    CopyProblem::NotRemoved {
        copy,
        directory: directory.to_str().unwrap().to_owned(),
        failure: failure.to_owned(),
    }
}

fn count_of(stage: &TaskStage, kind_name: &str) -> usize {
    events_named(&stage.events(), kind_name).len()
}

fn moment_of(stage: &TaskStage, kind_name: &str) -> Timestamp {
    events_named(&stage.events(), kind_name)
        .last()
        .unwrap()
        .occurrence
        .time
}

async fn removal_dates(client: &mut OperatorClient) -> Vec<(u64, Option<Timestamp>)> {
    soon(client.list_copies(PROJECT))
        .await
        .unwrap()
        .into_iter()
        .map(|copy| (copy.task, copy.removal_date))
        .collect()
}

#[tokio::test]
async fn interrupted_check_is_cleared_away_by_the_settings_and_not_by_the_journal() {
    let _place = Place::on_its_own();
    let stage_of_the_folders = tempfile::tempdir().unwrap();
    let folders = stage_of_the_folders.path().canonicalize().unwrap();
    let copies = folders.join("copies");
    let mut check = check_cut_by_a_kill(&format!(
        "[worktree]\nroot = {copies:?}\nteardown = ['note \"teardown ${{STACK_OF_THE_COPIES-without a stack}}\"']\n"
    ))
    .await;
    let first_copy = copies.join("web-check-first");
    let first_copy_outlived_the_daemon = first_copy.exists();
    let worktree_of_the_human = folders.join("worktree-of-the-human");
    git(
        &check.tasks.repository(),
        &[
            "worktree",
            "add",
            "--quiet",
            "--detach",
            worktree_of_the_human.to_str().unwrap(),
        ],
    );
    write(&worktree_of_the_human.join("draft.txt"), "not committed\n");
    let folder_that_colours_the_text = folders.join("red\u{1b}[31m");
    fs::create_dir(&folder_that_colours_the_text).unwrap();
    let trace = folders.join("trace-of-the-command");
    forge(
        &check.tasks,
        [
            EventKind::ReadinessStarted,
            EventKind::ReadinessRunsPlanned(PlannedRuns {
                first_copy: worktree_of_the_human.to_str().unwrap().to_owned(),
                second_copy: folder_that_colours_the_text.to_str().unwrap().to_owned(),
                setup: Vec::new(),
                gate: Vec::new(),
                teardown: vec![format!("touch '{}'", trace.display())],
                environment_variables: vec!["STACK_OF_THE_COPIES".to_owned()],
                limits: RunLimits {
                    copy_script_milliseconds: 1,
                    gate_command_milliseconds: 1,
                },
            }),
        ]
        .map(about_the_project),
    );

    client_after_the_answer(&mut check).await;
    check.wait_for(1, "readiness_cancelled");

    assert!(first_copy_outlived_the_daemon);
    assert!(!first_copy.exists());
    assert_eq!(
        notes_about_the_teardown(&check),
        ["teardown without a stack in web-check-first"]
    );
    assert!(!trace.exists());
    assert!(worktree_of_the_human.join("draft.txt").exists());
    assert_eq!(
        check.cancellations(),
        [(
            ReadinessCancellation::LeftByTheDaemon,
            vec![
                left(CheckedCopy::First, &worktree_of_the_human, LEFT_ALONE),
                left(
                    CheckedCopy::Second,
                    &folders.join(r"red\u{1b}[31m"),
                    LEFT_ALONE
                ),
            ]
        )]
    );
}

#[tokio::test]
async fn cleanup_cut_by_a_kill_is_done_by_the_next_start_without_another_question() {
    let _place = Place::on_its_own();
    let mut check = check_cut_by_a_kill(
        "[worktree]\nteardown = ['hold \"teardown $STACK_OF_THE_COPIES\"']\n\n\
         [safety]\nenv = [\"STACK_OF_THE_COPIES\"]\n",
    )
    .await;
    let processes = check.processes_of_the_hanging_command();
    let processes_outlived_the_daemon = processes.into_iter().all(process_is_alive);
    forge(&check.tasks, []);
    client_after_the_answer(&mut check).await;
    let teardown = format!("hold teardown {STACK_IN_THE_DAEMON}");
    check.wait_for_the_note(&teardown);
    check
        .tasks
        .wait_until_the_journal_holds_the_start_of("hold \"teardown");

    check.tasks.kill_daemon();
    check.start_daemon_with_the_stack();
    let mut client = client_after_a_restart(&check.tasks).await;
    wait_until("the second try to tear the copy down", || {
        notes_about_the_teardown(&check).len() == 2
    });
    let questions = items_about(&mut client, &the_journal()).await;
    check.release(&format!("teardown {STACK_IN_THE_DAEMON}"));
    check.wait_for(1, "readiness_cancelled");

    assert!(processes_outlived_the_daemon);
    check.wait_for_the_end_of(processes);
    assert_eq!(
        notes_about_the_teardown(&check),
        [(); 2].map(|()| format!("{teardown} in web-check-first"))
    );
    assert_eq!(questions, []);
    assert_eq!(
        check.cancellations(),
        [(ReadinessCancellation::LeftByTheDaemon, Vec::new())]
    );
    assert!(check.copies_on_the_disk().is_empty());
}

async fn questions_about_the_files(client: &mut OperatorClient) -> Vec<String> {
    soon(client.list_attention())
        .await
        .unwrap()
        .into_iter()
        .filter(|item| item.reason == AttentionReason::UnacceptedFiles)
        .map(|item| item.question)
        .collect()
}

struct AnswerRightBeforeTheKill {
    stage: TaskStage,
    survivor: LongProcess,
}

impl AnswerRightBeforeTheKill {
    async fn followed_by(events_after_the_answer: &[EventKind]) -> Self {
        let (approval, _client) = StageWithAnApproval::reached().await;
        let mut stage = approval.stage;
        let survivor = LongProcess::started_in_its_own_session();
        stage.kill_daemon();
        forge(
            &stage,
            [agent_started(survivor.pid(), survivor.start_time())],
        );
        stage.start_daemon_again();
        let mut client = client_after_a_restart(&stage).await;
        let found = question_about_the_journal(&mut client).await.number;
        stage.kill_daemon();
        let mut journal = stage.stage.open_journal_of(PROJECT);
        journal
            .append(about_the_project(EventKind::UnverifiedJournalAccepted {
                found,
            }))
            .unwrap();
        for kind in events_after_the_answer {
            journal.append(about_the_project(kind.clone())).unwrap();
        }
        Self { stage, survivor }
    }

    async fn client_after_the_next_start(&mut self) -> OperatorClient {
        self.stage.start_daemon_again();
        client_after_a_restart(&self.stage).await
    }
}

#[tokio::test]
async fn survivor_of_a_kill_right_after_the_answer_is_ended_by_the_next_start() {
    let mut answer = AnswerRightBeforeTheKill::followed_by(&[]).await;
    let survived_the_kill = !answer.survivor.has_ended();

    let mut client = answer.client_after_the_next_start().await;
    answer.survivor.wait_for_its_end();

    assert!(survived_the_kill);
    assert_eq!(items_about(&mut client, &the_journal()).await, []);
    assert_eq!(count_of(&answer.stage, "unverified_journal_found"), 1);
}

#[tokio::test]
async fn nobody_is_looked_for_when_arteld_went_on_after_the_answer() {
    let mut answer = AnswerRightBeforeTheKill::followed_by(&[EventKind::DaemonStopped]).await;

    let _client = answer.client_after_the_next_start().await;

    assert!(!answer.survivor.has_ended());
}

#[tokio::test]
async fn line_added_after_the_answer_hides_neither_the_survivor_nor_its_edit() {
    let mut answer = AnswerRightBeforeTheKill::followed_by(&[]).await;
    write_into_the_last_file_of_the_journal(&answer.stage, "jsonl", "added by the survivor\n");
    answer.stage.write_project_config(ONE_DAY);

    let mut client = answer.client_after_the_next_start().await;
    answer.survivor.wait_for_its_end();
    let questions = questions_about_the_files(&mut client).await;

    assert_eq!(count_of(&answer.stage, "foreign_lines_found"), 1);
    assert_eq!(questions.len(), 1);
    assert!(questions[0].contains(SOMEBODY_HIDDEN), "{}", questions[0]);
}

#[tokio::test]
async fn settings_changed_between_the_answer_and_the_next_start_wait_for_the_human() {
    let mut answer = AnswerRightBeforeTheKill::followed_by(&[]).await;
    answer.stage.write_project_config(ONE_DAY);

    let mut client = answer.client_after_the_next_start().await;
    let questions = questions_about_the_files(&mut client).await;

    assert_eq!(questions.len(), 1);
    assert!(questions[0].contains(SOMEBODY_HIDDEN), "{}", questions[0]);
}

#[tokio::test]
async fn answer_written_by_a_forged_line_ends_nobody() {
    let (approval, _client) = StageWithAnApproval::reached().await;
    let mut stage = approval.stage;
    let mut survivor = LongProcess::started_in_its_own_session();
    stage.kill_daemon();
    let number_of_the_forged_question = stage.events().last().unwrap().sequence_number + 2;
    forge(
        &stage,
        [
            agent_started(survivor.pid(), survivor.start_time()),
            about_the_project(EventKind::UnverifiedJournalFound {
                reason: UnverifiedJournalReason::RecordMissing,
                lines: 1,
            }),
            about_the_project(EventKind::UnverifiedJournalAccepted {
                found: number_of_the_forged_question,
            }),
        ],
    );

    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    let question = question_about_the_journal(&mut client).await;

    assert_eq!(question.reason, AttentionReason::UnverifiedJournal);
    assert!(!survivor.has_ended());
}

async fn check_whose_broken_settings_were_accepted(
    project_config: &str,
    broken_config: &str,
) -> ReadinessStage {
    let mut check = ReadinessStage::new();
    check.tasks.write_project_config(project_config);
    check.describe_the_gate(&["hang"]);
    let mut client = client_with_the_project(&check.tasks).await;
    soon(client.check_project(PROJECT)).await.unwrap();
    check.wait_for_the_recorded_start_of("hang");
    check.tasks.write_project_config(broken_config);
    accept_the_changed_files(&mut client).await;
    check.tasks.kill_daemon();
    forge(&check.tasks, []);
    check
}

#[tokio::test]
async fn copies_stay_and_are_named_when_the_accepted_settings_cannot_be_read() {
    let mut check = check_whose_broken_settings_were_accepted(
        "[worktree]\nteardown = [\"note teardown\"]\n",
        "[worktree]\nteardown = \"note teardown\"\n",
    )
    .await;

    client_after_the_answer(&mut check).await;
    check.wait_for(1, "readiness_cancelled");

    let copies = check.directory_of_the_copies();
    assert_eq!(
        check.cancellations(),
        [(
            ReadinessCancellation::LeftByTheDaemon,
            vec![
                left(
                    CheckedCopy::First,
                    &copies.join("web-check-first"),
                    UNREADABLE
                ),
                left(
                    CheckedCopy::Second,
                    &copies.join("web-check-second"),
                    UNREADABLE
                ),
            ]
        )]
    );
    assert_eq!(check.copies_on_the_disk(), ["web-check-first"]);
    assert_eq!(notes_about_the_teardown(&check), Vec::<String>::new());
}

#[tokio::test]
async fn copy_outside_the_usual_folder_is_named_too_when_the_settings_cannot_be_read() {
    let stage_of_the_folders = tempfile::tempdir().unwrap();
    let copies = stage_of_the_folders.path().canonicalize().unwrap();
    let mut check = check_whose_broken_settings_were_accepted(
        &format!("[worktree]\nroot = {copies:?}\nteardown = [\"note teardown\"]\n"),
        &format!("[worktree]\nroot = {copies:?}\nteardown = \"note teardown\"\n"),
    )
    .await;

    client_after_the_answer(&mut check).await;
    check.wait_for(1, "readiness_cancelled");

    let first_copy = copies.join("web-check-first");
    let problems = check.cancellations().remove(0).1;
    assert_eq!(
        problems[2..],
        [left(CheckedCopy::First, &first_copy, LEFT_ALONE)]
    );
    assert!(first_copy.exists());
    assert_eq!(notes_about_the_teardown(&check), Vec::<String>::new());
}

#[tokio::test]
async fn copy_of_a_task_closed_before_the_question_lives_its_days_after_the_answer() {
    let (approval, mut client) = StageWithAnApproval::reached().await;
    let closing = approval.lines_that_close_the_task();
    let mut stage = approval.stage;
    stage.write_project_config(ONE_DAY);
    accept_the_changed_files(&mut client).await;
    let copy = stage.copy_directory();
    write(&copy.join("draft.txt"), "not committed\n");
    stage.kill_daemon();
    turn_the_journals_back_by(3 * DAY, &stage);
    let long_ago = stage.events().last().unwrap().occurrence.time;
    forge(&stage, all_at(long_ago, closing));

    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    accept_the_journal(&mut client).await;
    stage.events_with(2, "copy_script_finished");
    let day_after_the_answer =
        moment_of(&stage, "unverified_journal_accepted") + SignedDuration::from_secs(DAY);
    let dates = removal_dates(&mut client).await;
    let mut client = client_after_seconds_without_the_daemon(&mut stage, 23 * HOUR).await;
    let copies_an_hour_before_the_date = removal_dates(&mut client).await.len();
    let _client = client_after_seconds_without_the_daemon(&mut stage, 2 * HOUR).await;
    let events = stage.events_with(1, "copy_removed");
    let removals = events_named(&events, "copy_removed");

    assert_eq!(dates, [(1, Some(day_after_the_answer))]);
    assert_eq!(copies_an_hour_before_the_date, 1);
    assert!(matches!(
        removals[0].occurrence.kind,
        EventKind::CopyRemoved {
            after_days: Some(1),
            ..
        }
    ));
    assert!(!copy.exists());
}

#[tokio::test]
async fn line_that_does_not_close_the_task_gives_its_copy_no_date() {
    let (approval, mut client) = StageWithAnApproval::reached().await;
    let mut stage = approval.stage;
    stage.write_project_config(ONE_DAY);
    accept_the_changed_files(&mut client).await;
    stage.kill_daemon();
    forge(
        &stage,
        [closed_as(TaskOutcome::Done), teardown_that_passed()].map(about_the_step),
    );
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    accept_the_journal(&mut client).await;

    let mut client = client_after_seconds_without_the_daemon(&mut stage, 2 * DAY).await;
    let task = soon(client.show_task(&approval.task)).await.unwrap();

    assert_eq!(task.outcome, None);
    assert_eq!(removal_dates(&mut client).await, [(1, None)]);
    assert_eq!(count_of(&stage, "copy_removed"), 0);
}

#[tokio::test]
async fn forged_folder_that_does_not_exist_does_not_take_the_real_copy_away() {
    let (approval, mut client) = StageWithAnApproval::reached().await;
    let mut stage = approval.stage;
    soon(client.abandon_task(&approval.task)).await.unwrap();
    stage.events_with(2, "copy_script_finished");
    let copy = stage.copy_directory();
    let mut created = events_named(&stage.events(), "copy_created")[0]
        .occurrence
        .kind
        .clone();
    let EventKind::CopyCreated { directory, .. } = &mut created else {
        panic!("not a creation of a copy: {created:?}");
    };
    *directory = stage.root().join("nowhere").display().to_string();
    stage.kill_daemon();
    save_the_copy_as_if_right_before_its_removal(&stage, &copy);
    forge(&stage, [about_the_step(created)]);

    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    accept_the_journal(&mut client).await;
    let copy_outlived_the_answer = copy.exists();
    stage.stop_daemon();
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;

    assert!(copy_outlived_the_answer);
    assert!(copy.exists());
    assert_eq!(removal_dates(&mut client).await, [(1, None)]);
    assert_eq!(count_of(&stage, "copy_removed"), 0);
}

#[tokio::test]
async fn task_closed_after_the_answer_counts_its_days_from_its_own_closing() {
    let (approval, mut client) = StageWithAnApproval::reached().await;
    let mut stage = approval.stage;
    stage.write_project_config(ONE_DAY);
    accept_the_changed_files(&mut client).await;
    stage.kill_daemon();
    forge(&stage, []);
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    accept_the_journal(&mut client).await;

    let mut client = client_after_seconds_without_the_daemon(&mut stage, 3 * DAY).await;
    soon(client.abandon_task(&approval.task)).await.unwrap();
    stage.events_with(2, "copy_script_finished");

    assert_eq!(
        removal_dates(&mut client).await,
        [(
            1,
            Some(moment_of(&stage, "task_closed") + SignedDuration::from_secs(DAY))
        )]
    );
}
