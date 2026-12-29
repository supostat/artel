mod daemon_stage;
mod held_sync;
mod journal_in_the_past;
mod journal_stage;
mod long_process;
mod readiness_stage;
mod repository_traces;
mod task_client;
mod task_stage;

use std::fs;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;

use artel_agents::{SessionLeader, StartsASession};
use artel_proto::{
    ContinuedTask, CopyScript, EventKind, Occurrence, OperatorClient, PlannedRuns,
    ReadinessCancellation, RestorePoint, RunLimits, TaskAddress, TaskOutcome,
};
use daemon_stage::{git, write};
use held_sync::{let_the_sync_pass, stage_with_a_held_sync, wait_until_the_sync_is_held};
use jiff::{SignedDuration, Timestamp};
use journal_in_the_past::turn_the_journals_back_by;
use journal_stage::{
    REFUSAL_OF_NEW_WORK, StageWithAnApproval, about_the_project, about_the_step,
    accept_the_journal, forge,
};
use long_process::LongProcess;
use readiness_stage::ReadinessStage;
use rustix::process::{Pid, Signal, kill_process_group};
use task_client::{
    accept_the_changed_files, client_after_a_restart, client_with_the_project, created_task,
    refusal_of, soon,
};
use task_stage::{
    PROJECT, TaskStage, events_named, name_of, names_of, process_is_alive, wait_until,
};

const LONG_ENOUGH_FOR_THE_CLEANUP_TO_START: Duration = Duration::from_secs(1);
const THREE_DAYS_IN_SECONDS: i64 = 3 * 24 * 60 * 60;
const NEIGHBOUR: &str = "docs";

const STEP_WITHOUT_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

async fn client_after_two_starts_that_leave(
    stage: &mut TaskStage,
    assert_everything_is_left: impl Fn(&TaskStage),
) -> OperatorClient {
    stage.start_daemon_again();
    thread::sleep(LONG_ENOUGH_FOR_THE_CLEANUP_TO_START);
    assert_everything_is_left(stage);
    stage.stop_daemon();
    stage.start_daemon_again();
    thread::sleep(LONG_ENOUGH_FOR_THE_CLEANUP_TO_START);
    assert_everything_is_left(stage);
    client_after_a_restart(stage).await
}

fn count_of(stage: &TaskStage, kind_name: &str) -> usize {
    events_named(&stage.events(), kind_name).len()
}

fn count_of_removed_and_kept_copies(stage: &TaskStage) -> usize {
    count_of(stage, "copy_removed") + count_of(stage, "copy_kept")
}

fn closed_as(outcome: TaskOutcome) -> EventKind {
    EventKind::TaskClosed {
        outcome,
        steps: 1,
        returns: 0,
        agent_milliseconds: 1000,
        human_wait_milliseconds: 1000,
    }
}

fn agent_process(process: &LongProcess, started_at: Timestamp) -> Occurrence {
    about_the_step(EventKind::AgentStarted {
        pid: process.pid(),
        started_at,
    })
}

#[tokio::test]
async fn interrupted_check_is_cleared_away_only_after_the_answer() {
    let mut check = ReadinessStage::new();
    let pid_file = check.tasks.root().join("child.pid");
    check.tasks.write_project_config(&format!(
        "[worktree]\nteardown = [{:?}]\n",
        format!(
            "case $(ps -o stat= -p $(cat '{}')) in ''|Z*) note teardown;; *) note overlap;; esac",
            pid_file.display()
        )
    ));
    check.describe_the_gate(&["hang"]);
    let mut client = client_with_the_project(&check.tasks).await;
    soon(client.check_project(PROJECT)).await.unwrap();
    let processes = check.processes_of_the_hanging_command();
    let copies = check.copies_on_the_disk();
    let notes = check.notes();
    check.tasks.kill_daemon();
    forge(&check.tasks, []);

    let root = check.tasks.root();
    let directory_of_the_copies = check.directory_of_the_copies();
    let mut client = client_after_two_starts_that_leave(&mut check.tasks, |stage| {
        assert!(processes.into_iter().all(process_is_alive));
        assert!(
            copies
                .iter()
                .all(|copy| directory_of_the_copies.join(copy).exists())
        );
        assert_eq!(
            fs::read_to_string(root.join("notes"))
                .unwrap()
                .lines()
                .count(),
            notes.len()
        );
        assert_eq!(count_of(stage, "readiness_cancelled"), 0);
    })
    .await;
    accept_the_journal(&mut client).await;
    check.wait_for(1, "readiness_cancelled");

    check.wait_for_the_end_of(processes);
    assert!(!copies.is_empty());
    assert_eq!(
        check.cancellations(),
        [(ReadinessCancellation::LeftByTheDaemon, Vec::new())]
    );
    assert!(check.copies_on_the_disk().is_empty());
    let notes_after_the_answer = check.notes().split_off(notes.len());
    assert!(!notes_after_the_answer.is_empty());
    assert!(
        notes_after_the_answer
            .iter()
            .all(|note| note.starts_with("teardown in")),
        "{notes_after_the_answer:#?}"
    );
}

#[tokio::test]
async fn forged_check_runs_no_command_and_leaves_the_worktree_of_the_human() {
    let (approval, _client) = StageWithAnApproval::reached().await;
    let mut stage = approval.stage;
    let worktree = stage.root().join("worktree-of-the-human");
    git(
        &stage.repository(),
        &[
            "worktree",
            "add",
            "--quiet",
            "--detach",
            worktree.to_str().unwrap(),
        ],
    );
    write(&worktree.join("draft.txt"), "not committed\n");
    let trace = stage.root().join("trace-of-the-command");
    stage.kill_daemon();
    let planned = PlannedRuns {
        first_copy: worktree.to_str().unwrap().to_owned(),
        second_copy: stage.root().join("nowhere").to_str().unwrap().to_owned(),
        setup: Vec::new(),
        gate: Vec::new(),
        teardown: vec![format!("touch '{}'", trace.display())],
        environment_variables: Vec::new(),
        limits: RunLimits {
            copy_script_milliseconds: 10_000,
            gate_command_milliseconds: 10_000,
        },
    };
    forge(
        &stage,
        [
            EventKind::ReadinessStarted,
            EventKind::ReadinessRunsPlanned(planned),
        ]
        .map(about_the_project),
    );

    client_after_two_starts_that_leave(&mut stage, |stage| {
        assert!(!trace.exists());
        assert!(worktree.join("draft.txt").exists());
        assert_eq!(count_of(stage, "readiness_cancelled"), 0);
    })
    .await;
}

#[tokio::test]
async fn only_a_named_leader_of_its_session_that_started_when_the_line_says_is_ended() {
    let (approval, _client) = StageWithAnApproval::reached().await;
    let mut stage = approval.stage;
    let mut survivor = LongProcess::started_in_its_own_session();
    let mut started_at_another_time = LongProcess::started_in_its_own_session();
    let mut without_its_own_session = LongProcess::started_in_its_own_group();
    stage.kill_daemon();
    forge(
        &stage,
        [
            agent_process(&survivor, survivor.start_time()),
            agent_process(
                &started_at_another_time,
                started_at_another_time.start_time() - SignedDuration::from_hours(1),
            ),
            agent_process(
                &without_its_own_session,
                without_its_own_session.start_time(),
            ),
            about_the_project(EventKind::DaemonStarted { keeps_ledger: true }),
        ],
    );
    let named = [
        &survivor,
        &started_at_another_time,
        &without_its_own_session,
    ]
    .map(LongProcess::start_time);

    let pids = [
        &survivor,
        &started_at_another_time,
        &without_its_own_session,
    ]
    .map(LongProcess::pid);
    let mut client = client_after_two_starts_that_leave(&mut stage, |_| {
        assert_eq!(
            pids.map(artel_agents::start_time_of_process),
            named.map(Some)
        );
    })
    .await;
    assert!(!survivor.has_ended());
    accept_the_journal(&mut client).await;

    survivor.wait_for_its_end();
    assert!(!started_at_another_time.has_ended());
    assert!(!without_its_own_session.has_ended());
}

struct ShellThatStartsArteld {
    leader: SessionLeader,
    shell: Child,
}

impl ShellThatStartsArteld {
    fn waiting_beside(stage: &TaskStage, script_with_arteld: &str) -> Self {
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(format!(
                "until test -f '{}'; do sleep 0.02; done; {script_with_arteld}",
                Self::permission_to_start(stage).display()
            ))
            .env_clear()
            .env("HOME", stage.stage.home_directory())
            .env("PATH", stage.stage.path_with_the_programs())
            .env("ARTELD", env!("CARGO_BIN_EXE_arteld"))
            .env("CONFIG", stage.stage.config_directory())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let (leader, shell) = command.start_a_session().unwrap();
        Self { leader, shell }
    }

    fn permission_to_start(stage: &TaskStage) -> PathBuf {
        stage.root().join("arteld-may-start")
    }

    async fn client_of_its_arteld(&self, stage: &TaskStage) -> OperatorClient {
        write(&Self::permission_to_start(stage), "");
        let socket = stage.stage.operator_socket();
        wait_until("the start of arteld by the shell", || {
            UnixStream::connect(&socket).is_ok()
        });
        client_after_a_restart(stage).await
    }
}

impl Drop for ShellThatStartsArteld {
    fn drop(&mut self) {
        let _the_group_may_have_ended =
            kill_process_group(Pid::from_child(&self.shell), Signal::KILL);
        self.shell.wait().unwrap();
    }
}

#[tokio::test]
async fn arteld_ends_neither_its_ancestor_nor_the_leader_of_its_session() {
    for script in [
        "\"$ARTELD\" --config-dir \"$CONFIG\" & wait",
        "(\"$ARTELD\" --config-dir \"$CONFIG\" &); sleep 600",
    ] {
        let (approval, _client) = StageWithAnApproval::reached().await;
        let mut stage = approval.stage;
        let mut survivor = LongProcess::started_in_its_own_session();
        stage.kill_daemon();
        let mut shell = ShellThatStartsArteld::waiting_beside(&stage, script);
        forge(
            &stage,
            [
                about_the_step(EventKind::AgentStarted {
                    pid: shell.leader.pid,
                    started_at: shell.leader.started_at.unwrap(),
                }),
                agent_process(&survivor, survivor.start_time()),
            ],
        );

        let mut client = shell.client_of_its_arteld(&stage).await;
        accept_the_journal(&mut client).await;
        survivor.wait_for_its_end();
        let projects = soon(client.list_projects()).await.unwrap();

        assert_eq!(projects.len(), 1, "{script}");
        assert_eq!(shell.shell.try_wait().unwrap(), None, "{script}");
    }
}

#[tokio::test]
async fn gate_of_the_earlier_arteld_ends_after_the_answer_and_before_the_next_gate() {
    let mut stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "single_turn");
    let pid_file = stage.root().join("gate.pids");
    let overlap = stage.root().join("two-gates-at-once");
    stage.write_workflow(
        "feature",
        &format!(
            r#"
[[step]]
id = "implement"
instruction = "Make the gate pass."
gate = ["test -f {pids} || exec bash -c 'set -m; sleep 600 & echo $$ $! > {pids}; wait'; for pid in $(cat {pids}); do case $(ps -o stat= -p $pid) in ''|Z*) ;; *) touch {overlap};; esac; done"]
base_gate = false
"#,
            pids = pid_file.display(),
            overlap = overlap.display()
        ),
    );
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with(1, "gate_started");
    wait_until("the gate to start its child", || {
        fs::read_to_string(&pid_file).is_ok_and(|written| written.ends_with('\n'))
    });
    let processes: Vec<u32> = fs::read_to_string(&pid_file)
        .unwrap()
        .split_whitespace()
        .map(|pid| pid.parse().unwrap())
        .collect();
    stage.kill_daemon();
    forge(&stage, []);

    let mut client = client_after_two_starts_that_leave(&mut stage, |stage| {
        assert!(processes.iter().copied().all(process_is_alive));
        assert_eq!(count_of(stage, "gate_started"), 1);
    })
    .await;
    accept_the_journal(&mut client).await;
    stage.events_with(1, "task_closed");

    assert_eq!(processes.len(), 2);
    assert_eq!(count_of(&stage, "gate_started"), 2);
    assert!(!overlap.exists());
    wait_until("the processes of the earlier gate to end", || {
        !processes.iter().copied().any(process_is_alive)
    });
}

#[tokio::test]
async fn copy_of_a_task_closed_long_ago_by_a_forged_line_stays_and_has_no_date() {
    let (approval, mut client) = StageWithAnApproval::reached().await;
    let mut stage = approval.stage;
    stage.write_project_config("[worktree]\nkeep_days = 1\n");
    accept_the_changed_files(&mut client).await;
    let draft = stage.copy_directory().join("draft.txt");
    write(&draft, "not committed\n");
    stage.kill_daemon();
    turn_the_journals_back_by(THREE_DAYS_IN_SECONDS, &stage);
    forge(
        &stage,
        [Occurrence {
            time: stage.events().last().unwrap().occurrence.time,
            ..about_the_step(closed_as(TaskOutcome::Done))
        }],
    );

    let mut client = client_after_two_starts_that_leave(&mut stage, |stage| {
        assert!(draft.exists());
        assert_eq!(count_of_removed_and_kept_copies(stage), 0);
    })
    .await;
    let copies = soon(client.list_copies(PROJECT)).await.unwrap();

    assert_eq!(
        copies
            .iter()
            .map(|copy| (copy.task, copy.removal_date))
            .collect::<Vec<_>>(),
        [(1, None)]
    );
}

#[tokio::test]
async fn missing_copy_of_a_task_closed_before_the_question_is_recorded_only_after_the_answer() {
    let (approval, mut client) = StageWithAnApproval::reached().await;
    let mut stage = approval.stage;
    soon(client.abandon_task(&approval.task)).await.unwrap();
    stage.events_with(2, "copy_script_finished");
    let copy = stage.copy_directory();
    stage.kill_daemon();
    let repository = stage.repository();
    let checkpoint = git(
        &copy,
        &["commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "before"],
    );
    git(
        &repository,
        &[
            "update-ref",
            "refs/checkpoints/1/before-removal",
            &checkpoint,
        ],
    );
    git(
        &repository,
        &["worktree", "remove", "--force", copy.to_str().unwrap()],
    );
    forge(&stage, []);

    let mut client = client_after_two_starts_that_leave(&mut stage, |stage| {
        assert_eq!(count_of_removed_and_kept_copies(stage), 0);
    })
    .await;
    accept_the_journal(&mut client).await;

    stage.events_with(1, "copy_removed");
}

#[tokio::test]
async fn copy_a_forged_task_was_to_replace_is_recorded_as_gone_only_after_the_answer() {
    let (approval, mut client) = StageWithAnApproval::reached().await;
    let mut stage = approval.stage;
    soon(client.abandon_task(&approval.task)).await.unwrap();
    stage.events_with(2, "copy_script_finished");
    let copy = stage.copy_directory();
    let mut created = events_named(&stage.events(), "task_created")[0]
        .occurrence
        .kind
        .clone();
    let EventKind::TaskCreated { continues, .. } = &mut created else {
        panic!("not a creation of a task: {created:?}");
    };
    *continues = Some(ContinuedTask {
        task: 1,
        copy_of_task: None,
        saved_work: None,
        accepted_work: None,
    });
    stage.kill_daemon();
    git(
        &stage.repository(),
        &["worktree", "remove", "--force", copy.to_str().unwrap()],
    );
    forge(
        &stage,
        [created, closed_as(TaskOutcome::Abandoned)].map(|kind| Occurrence {
            task: Some(2),
            ..about_the_project(kind)
        }),
    );

    let mut client = client_after_two_starts_that_leave(&mut stage, |stage| {
        assert_eq!(count_of_removed_and_kept_copies(stage), 0);
    })
    .await;
    accept_the_journal(&mut client).await;

    let events = stage.events_with(1, "copy_removed");
    assert_eq!(
        events_named(&events, "copy_removed")[0].occurrence.task,
        Some(1)
    );
}

#[tokio::test]
async fn teardown_of_a_task_closed_by_a_forged_line_runs_only_after_the_answer() {
    let (approval, _client) = StageWithAnApproval::reached().await;
    let mut forged = approval.end_of_the_last_step().to_vec();
    forged.extend([EventKind::StepPassed, closed_as(TaskOutcome::Done)]);
    let task = approval.task.clone();
    let mut stage = approval.stage;
    stage.kill_daemon();
    forge(&stage, forged.into_iter().map(about_the_step));

    let mut client = client_after_two_starts_that_leave(&mut stage, |stage| {
        assert_eq!(count_of(stage, "copy_script_finished"), 1);
    })
    .await;
    let refusal = refusal_of(soon(client.remove_copy(&task, true)).await);
    accept_the_journal(&mut client).await;
    stage.events_with(2, "copy_script_finished");
    let removed = soon(client.remove_copy(&task, true)).await.unwrap();

    assert_eq!(refusal, REFUSAL_OF_NEW_WORK);
    assert_eq!(removed.outcome, Some(TaskOutcome::Done));
}

#[tokio::test]
async fn restore_asked_for_by_a_forged_line_waits_for_the_answer() {
    let mut stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "single_turn");
    let commands = stage.root().join("commands-of-the-stack");
    stage.write_workflow("feature", STEP_WITHOUT_A_GATE);
    stage.write_project_config(&format!(
        "[worktree]\nsnapshot = [\"echo saved >> '{commands}'\"]\nrestore = [\"echo returned >> '{commands}'\"]\n",
        commands = commands.display()
    ));
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    let draft = stage.copy_directory().join("draft.txt");
    write(&draft, "not committed\n");
    stage.kill_daemon();
    forge(
        &stage,
        [about_the_step(EventKind::RestoreRequested {
            to: RestorePoint::BeforeTurn(1),
        })],
    );

    let mut client = client_after_two_starts_that_leave(&mut stage, |stage| {
        assert_eq!(fs::read_to_string(&commands).unwrap(), "saved\n");
        assert!(draft.exists());
        assert_eq!(count_of(stage, "checkpoint_restored"), 0);
    })
    .await;
    let refusal = refusal_of(soon(client.restore_task(&task, RestorePoint::BeforeTurn(1))).await);
    accept_the_journal(&mut client).await;
    wait_until("the end of the restore", || {
        fs::read_to_string(&commands).unwrap() == "saved\nsaved\nreturned\n"
    });

    assert!(
        refusal.starts_with("a restore of task 1 is not over"),
        "{refusal}"
    );
    assert!(!draft.exists());
}

fn order_of_the_undoing_and_the_teardown(stage: &TaskStage) -> Vec<String> {
    stage
        .events()
        .iter()
        .filter(|event| {
            matches!(
                event.occurrence.kind,
                EventKind::TaskClosed { .. }
                    | EventKind::UnverifiedJournalAccepted { .. }
                    | EventKind::BranchSyncFinished(_)
                    | EventKind::CopyScriptFinished {
                        script: CopyScript::Teardown,
                        ..
                    }
            )
        })
        .map(name_of)
        .collect()
}

#[tokio::test]
async fn interrupted_sync_is_undone_after_the_answer_and_the_teardown_waits_with_it() {
    let mut stage = stage_with_a_held_sync("");
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    let git_of_the_sync = wait_until_the_sync_is_held(&stage);
    let copy = stage.copy_directory();
    stage.kill_daemon();
    let rebase =
        PathBuf::from(git(&copy, &["rev-parse", "--absolute-git-dir"])).join("rebase-merge");
    forge(&stage, []);

    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    let refusal_to_restore =
        refusal_of(soon(client.restore_task(&task, RestorePoint::BeforeTurn(1))).await);
    soon(client.abandon_task(&task)).await.unwrap();
    let refusal_to_remove = refusal_of(soon(client.remove_copy(&task, true)).await);
    stage.stop_daemon();
    let mut client = client_after_two_starts_that_leave(&mut stage, |stage| {
        assert!(process_is_alive(git_of_the_sync));
        assert!(rebase.exists());
        assert_eq!(
            order_of_the_undoing_and_the_teardown(stage),
            ["task_closed"]
        );
    })
    .await;
    let_the_sync_pass(&stage);
    accept_the_journal(&mut client).await;
    stage.events_with(2, "copy_script_finished");

    assert_eq!(
        [refusal_to_restore, refusal_to_remove],
        [REFUSAL_OF_NEW_WORK; 2]
    );
    assert!(!process_is_alive(git_of_the_sync));
    assert!(!rebase.exists());
    assert_eq!(
        order_of_the_undoing_and_the_teardown(&stage),
        [
            "task_closed",
            "unverified_journal_accepted",
            "branch_sync_finished",
            "copy_script_finished"
        ]
    );
}

#[tokio::test]
async fn task_the_human_abandons_before_the_answer_is_torn_down_at_once() {
    let (approval, _client) = StageWithAnApproval::reached().await;
    let task: TaskAddress = approval.task.clone();
    let mut stage = approval.stage;
    stage.kill_daemon();
    forge(&stage, []);
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;

    soon(client.abandon_task(&task)).await.unwrap();
    stage.events_with(2, "copy_script_finished");
    let removed = soon(client.remove_copy(&task, true)).await.unwrap();

    assert_eq!(removed.outcome, Some(TaskOutcome::Abandoned));
    assert_eq!(count_of(&stage, "unverified_journal_accepted"), 0);
}

#[tokio::test]
async fn neighbour_with_a_verified_journal_is_cleaned_up_at_the_start() {
    let (approval, mut client) = StageWithAnApproval::reached().await;
    let mut stage = approval.stage;
    let repository = stage.stage.repository("docs-repository");
    soon(client.add_project(NEIGHBOUR, &repository))
        .await
        .unwrap();
    let mut process_of_the_neighbour = LongProcess::started_in_its_own_session();
    let mut process_of_the_project = LongProcess::started_in_its_own_session();
    stage.kill_daemon();
    let mut journal = stage.stage.open_journal_of(NEIGHBOUR);
    for kind in [
        EventKind::AgentStarted {
            pid: process_of_the_neighbour.pid(),
            started_at: process_of_the_neighbour.start_time(),
        },
        EventKind::ReadinessStarted,
    ] {
        journal.append(about_the_project(kind)).unwrap();
    }
    drop(journal);
    forge(
        &stage,
        [
            agent_process(&process_of_the_project, process_of_the_project.start_time()),
            about_the_project(EventKind::ReadinessStarted),
        ],
    );

    stage.start_daemon_again();
    process_of_the_neighbour.wait_for_its_end();
    wait_until("the end of the check of the neighbour", || {
        names_of(&stage.events_of(NEIGHBOUR)).contains(&"readiness_cancelled".to_owned())
    });

    assert!(!process_of_the_project.has_ended());
    assert_eq!(count_of(&stage, "readiness_cancelled"), 0);
}
