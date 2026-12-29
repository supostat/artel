mod daemon_stage;
mod readiness_stage;
mod repository_traces;
mod task_client;
mod task_stage;

use std::ffi::OsString;
use std::fs;

use artel_proto::{CheckStage, CheckedCopy, EventKind, OperatorClient, ReadinessCancellation};
use daemon_stage::write;
use readiness_stage::ReadinessStage;
use task_client::{
    accept_the_changed_files, client_after_a_restart, client_with_the_project, refusal_of, soon,
};
use task_stage::{PROJECT, events_named, process_is_alive, wait_until};

const FIRST: CheckedCopy = CheckedCopy::First;
const SECOND: CheckedCopy = CheckedCopy::Second;

const SETUP_AND_TEARDOWN: &str =
    "[worktree]\nsetup = [\"note setup\"]\nteardown = [\"note teardown\"]\n";

const TEARDOWN_THAT_WAITS: &str = "[worktree]\nteardown = [\"hold teardown\"]\n";

const TEARDOWN_THAT_NAMES_THE_STACK: &str =
    "[worktree]\nteardown = ['note \"teardown ${STACK_OF_THE_COPIES-without a stack}\"']\n";

const LIST_WITH_THE_STACK: &str = "[safety]\nenv = [\"STACK_OF_THE_COPIES\"]\n";

const STACK_IN_THE_DAEMON: &str = "stack-of-the-human";

const STILL_BEING_CLEARED_AWAY: &str = "the last readiness check of project `web` is being cleared away: \
     its commands end and its working copies are removed, try again after that";

fn start_the_daemon_with_the_stack(stage: &mut ReadinessStage) {
    let variables = [
        ("HOME", stage.tasks.stage.home_directory().into_os_string()),
        ("PATH", stage.tasks.stage.path_with_the_programs()),
        ("STACK_OF_THE_COPIES", OsString::from(STACK_IN_THE_DAEMON)),
    ];
    stage.tasks.start_daemon_again_with_only(&variables);
}

async fn stage_whose_config_changed_after_the_daemon_was_killed(
    config_at_the_start: &str,
    config_after_the_kill: &str,
) -> ReadinessStage {
    let mut stage = ReadinessStage::new();
    stage.tasks.stop_daemon();
    start_the_daemon_with_the_stack(&mut stage);
    stage.tasks.write_project_config(config_at_the_start);
    stage.describe_the_gate(&["hang"]);
    start_a_check(&stage).await;
    stage.wait_for_the_recorded_start_of("hang");

    stage.tasks.kill_daemon();
    stage.tasks.write_project_config(config_after_the_kill);
    start_the_daemon_with_the_stack(&mut stage);
    stage.wait_for(1, "readiness_cancelled");
    stage
}

fn variables_named_in_the_plan(stage: &ReadinessStage) -> Vec<Vec<String>> {
    stage
        .tasks
        .events()
        .into_iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::ReadinessRunsPlanned(planned_runs) => {
                Some(planned_runs.environment_variables)
            }
            _ => None,
        })
        .collect()
}

async fn start_a_check(stage: &ReadinessStage) -> OperatorClient {
    let mut client = client_with_the_project(&stage.tasks).await;
    soon(client.check_project(PROJECT)).await.unwrap();
    client
}

fn assert_nothing_is_left_but_one_cancellation(
    stage: &ReadinessStage,
    reason: ReadinessCancellation,
) {
    assert_eq!(stage.cancellations(), [(reason, Vec::new())]);
    assert!(stage.copies_on_the_disk().is_empty());
}

#[tokio::test]
async fn a_stop_in_the_middle_of_the_gate_ends_its_processes_and_tears_the_copy_down() {
    let stage = ReadinessStage::new();
    stage.tasks.write_project_config(SETUP_AND_TEARDOWN);
    stage.describe_the_gate(&["true"]);
    let mut client = client_with_the_project(&stage.tasks).await;
    let traces_before = stage.traces();
    let earlier_report = stage.report_of_a_new_check(&mut client).await;
    stage.describe_the_gate(&["hang", "note after"]);
    let started = soon(client.check_project(PROJECT)).await.unwrap();
    let processes = stage.processes_of_the_hanging_command();
    let stages_before = stage.stages().len();

    let stopped = soon(client.stop_project_check(PROJECT)).await.unwrap();
    stage.wait_for(1, "readiness_cancelled");
    let last_report = soon(client.project_readiness(PROJECT)).await.unwrap();

    assert_eq!(stopped.started_by_event, started.started_by_event);
    assert!(processes.iter().all(|pid| !process_is_alive(*pid)));
    assert_eq!(
        stage.stages()[stages_before..],
        [(FIRST, CheckStage::Teardown)]
    );
    assert!(!stage.notes().iter().any(|note| note.starts_with("after")));
    assert_nothing_is_left_but_one_cancellation(&stage, ReadinessCancellation::StoppedByTheHuman);
    assert_eq!(stage.traces(), traces_before);
    assert_eq!(last_report, earlier_report);
}

#[tokio::test]
async fn a_stop_in_the_middle_of_the_second_setup_tears_both_copies_down() {
    let stage = ReadinessStage::new();
    let first_is_set_up = stage.tasks.root().join("first-is-set-up");
    stage.tasks.write_project_config(&format!(
        "[worktree]\nsetup = [\"mkdir '{}' || hang\", \"note late\"]\nteardown = [\"note teardown\"]\n",
        first_is_set_up.display()
    ));
    stage.describe_the_gate(&["note gate"]);
    let mut client = client_with_the_project(&stage.tasks).await;
    let traces_before = stage.traces();
    soon(client.check_project(PROJECT)).await.unwrap();
    stage.wait_for_the_note("hang in web-check-second");

    soon(client.stop_project_check(PROJECT)).await.unwrap();
    stage.wait_for(1, "readiness_cancelled");

    let notes = stage.notes();
    assert_eq!(
        notes
            .iter()
            .map(|note| note.split(" of ").next().unwrap())
            .collect::<Vec<_>>(),
        [
            "late in web-check-first",
            "gate in web-check-first",
            "hang in web-check-second",
            "teardown in web-check-first",
            "teardown in web-check-second",
        ]
    );
    assert_nothing_is_left_but_one_cancellation(&stage, ReadinessCancellation::StoppedByTheHuman);
    assert_eq!(stage.traces(), traces_before);
}

#[tokio::test]
async fn while_a_stopped_check_is_torn_down_a_new_one_is_refused() {
    let stage = ReadinessStage::new();
    stage.tasks.write_project_config(TEARDOWN_THAT_WAITS);
    stage.describe_the_gate(&["hang"]);
    let mut client = start_a_check(&stage).await;
    stage.wait_for_the_note("hang");

    let stopped = soon(client.stop_project_check(PROJECT)).await.unwrap();
    stage.wait_for_the_note("hold teardown");
    let too_early = refusal_of(soon(client.check_project(PROJECT)).await);
    let stopped_again = soon(client.stop_project_check(PROJECT)).await.unwrap();
    let cancellations_before_the_end = stage.cancellations();
    stage.release("teardown");
    stage.wait_for(1, "readiness_cancelled");
    stage.describe_the_gate(&["true"]);
    let next_report = stage.report_of_a_new_check(&mut client).await;

    assert_eq!(too_early, STILL_BEING_CLEARED_AWAY);
    assert_eq!(stopped_again, stopped);
    assert!(cancellations_before_the_end.is_empty());
    assert!(!next_report.runs.have_a_problem());
}

#[tokio::test]
async fn a_stop_during_a_teardown_lets_the_teardown_end() {
    let stage = ReadinessStage::new();
    stage.tasks.write_project_config(TEARDOWN_THAT_WAITS);
    stage.describe_the_gate(&["note gate"]);
    let mut client = start_a_check(&stage).await;
    stage.wait_for_the_note("hold teardown in web-check-first");

    soon(client.stop_project_check(PROJECT)).await.unwrap();
    stage.release("teardown");
    stage.wait_for(1, "readiness_cancelled");

    assert_eq!(
        stage.stages(),
        [
            (FIRST, CheckStage::Gate),
            (FIRST, CheckStage::Teardown),
            (SECOND, CheckStage::Teardown),
        ]
    );
    assert_eq!(
        events_named(&stage.tasks.events(), "check_command_finished").len(),
        3
    );
    assert_nothing_is_left_but_one_cancellation(&stage, ReadinessCancellation::StoppedByTheHuman);
}

#[tokio::test]
async fn after_a_killed_daemon_the_next_one_ends_the_processes_and_removes_the_copies() {
    let mut stage = ReadinessStage::new();
    stage.tasks.write_project_config(TEARDOWN_THAT_WAITS);
    stage.describe_the_gate(&["hang"]);
    let mut client = client_with_the_project(&stage.tasks).await;
    let traces_before = stage.traces();
    soon(client.check_project(PROJECT)).await.unwrap();
    let processes = stage.processes_of_the_hanging_command();

    stage.tasks.kill_daemon();
    let processes_outlived_the_daemon = processes.iter().all(|pid| process_is_alive(*pid));
    let copies_left = stage.copies_on_the_disk();
    stage
        .tasks
        .write_project_config("[worktree]\nteardown = [\"note teardown of the new config\"]\n");
    stage.tasks.start_daemon_again();
    let mut client = client_after_a_restart(&stage.tasks).await;
    stage.wait_for_the_note("hold teardown in web-check-first");
    let too_early = refusal_of(soon(client.check_project(PROJECT)).await);
    let cancellations_before_the_end = stage.cancellations();
    stage.release("teardown");
    stage.wait_for(1, "readiness_cancelled");

    assert!(processes_outlived_the_daemon);
    assert_eq!(copies_left, ["web-check-first"]);
    stage.wait_for_the_end_of(processes);
    assert_eq!(too_early, STILL_BEING_CLEARED_AWAY);
    assert!(cancellations_before_the_end.is_empty());
    assert_eq!(stage.notes().len(), 2, "{:#?}", stage.notes());
    assert_nothing_is_left_but_one_cancellation(&stage, ReadinessCancellation::LeftByTheDaemon);
    assert_eq!(stage.traces(), traces_before);
}

#[tokio::test]
async fn the_teardown_after_a_killed_daemon_gets_the_variables_listed_when_the_check_began() {
    let stage = stage_whose_config_changed_after_the_daemon_was_killed(
        &format!("{TEARDOWN_THAT_NAMES_THE_STACK}\n{LIST_WITH_THE_STACK}"),
        TEARDOWN_THAT_NAMES_THE_STACK,
    )
    .await;

    stage.wait_for_the_note(&format!(
        "teardown {STACK_IN_THE_DAEMON} in web-check-first"
    ));
    assert_eq!(
        variables_named_in_the_plan(&stage),
        [["STACK_OF_THE_COPIES"]]
    );
    let journal_directory = stage
        .tasks
        .stage
        .data_directory()
        .join("projects")
        .join(PROJECT)
        .join("journal");
    for day_file in fs::read_dir(journal_directory).unwrap() {
        let written = fs::read_to_string(day_file.unwrap().path()).unwrap();
        assert!(!written.contains(STACK_IN_THE_DAEMON), "{written}");
    }
    assert_nothing_is_left_but_one_cancellation(&stage, ReadinessCancellation::LeftByTheDaemon);
}

#[tokio::test]
async fn a_list_written_after_the_daemon_was_killed_does_not_reach_the_teardown() {
    let stage = stage_whose_config_changed_after_the_daemon_was_killed(
        TEARDOWN_THAT_NAMES_THE_STACK,
        &format!("{TEARDOWN_THAT_NAMES_THE_STACK}\n{LIST_WITH_THE_STACK}"),
    )
    .await;

    stage.wait_for_the_note("teardown without a stack in web-check-first");
    assert_eq!(variables_named_in_the_plan(&stage), [Vec::<String>::new()]);
    assert_nothing_is_left_but_one_cancellation(&stage, ReadinessCancellation::LeftByTheDaemon);
}

#[tokio::test]
async fn both_copies_are_cleared_away_even_when_the_clearing_itself_was_killed() {
    let mut stage = ReadinessStage::new();
    stage.tasks.write_project_config(&format!(
        "[worktree]\nsetup = [\"mkdir '{}' || hang\"]\nteardown = [\"hold teardown\"]\n",
        stage.tasks.root().join("first-is-set-up").display()
    ));
    stage.describe_the_gate(&["note gate"]);
    let mut client = client_with_the_project(&stage.tasks).await;
    let traces_before = stage.traces();
    soon(client.check_project(PROJECT)).await.unwrap();
    stage.wait_for_the_note("hang in web-check-second");
    stage.wait_for_the_recorded_start_of("hang");
    stage.tasks.kill_daemon();
    let copies_left = stage.copies_on_the_disk();
    stage.tasks.start_daemon_again();
    stage.wait_for_the_recorded_start_of("hold teardown");

    stage.tasks.kill_daemon();
    let teardown_of_the_killed_daemon = stage.started_commands().last().cloned();
    stage.tasks.start_daemon_again();
    wait_until("the second try to tear the first copy down", || {
        stage
            .notes()
            .iter()
            .filter(|note| note.starts_with("hold teardown in web-check-first"))
            .count()
            == 2
    });
    stage.release("teardown");
    stage.wait_for(1, "readiness_cancelled");

    assert_eq!(copies_left, ["web-check-first", "web-check-second"]);
    let (command, pid) = teardown_of_the_killed_daemon.unwrap();
    assert_eq!(command, "hold teardown");
    assert!(!process_is_alive(pid));
    assert_nothing_is_left_but_one_cancellation(&stage, ReadinessCancellation::LeftByTheDaemon);
    assert_eq!(stage.traces(), traces_before);
}

#[tokio::test]
async fn a_daemon_that_leaves_ends_the_command_and_leaves_the_teardown_to_the_next_one() {
    let mut stage = ReadinessStage::new();
    stage.tasks.write_project_config(SETUP_AND_TEARDOWN);
    stage.describe_the_gate(&["hang"]);
    start_a_check(&stage).await;
    let processes = stage.processes_of_the_hanging_command();

    stage.tasks.stop_daemon();
    let processes_ended = processes.iter().all(|pid| !process_is_alive(*pid));
    let notes_of_the_first_daemon = stage.notes();
    stage.tasks.start_daemon_again();
    stage.wait_for(1, "readiness_cancelled");

    assert!(processes_ended);
    assert!(
        !notes_of_the_first_daemon
            .iter()
            .any(|note| note.starts_with("teardown"))
    );
    stage.wait_for_the_note("teardown in web-check-first");
    assert_nothing_is_left_but_one_cancellation(&stage, ReadinessCancellation::LeftByTheDaemon);
}

#[tokio::test]
async fn a_config_broken_since_then_does_not_keep_the_copies_from_being_removed() {
    let mut stage = ReadinessStage::new();
    stage.tasks.write_project_config(SETUP_AND_TEARDOWN);
    stage.describe_the_gate(&["hang"]);
    start_a_check(&stage).await;
    stage.wait_for_the_recorded_start_of("hang");
    stage.tasks.kill_daemon();
    stage
        .tasks
        .write_project_config("[worktree]\nsetup = \"npm ci\"\n");

    stage.tasks.start_daemon_again();
    stage.wait_for(1, "readiness_cancelled");

    stage.wait_for_the_note("teardown in web-check-first");
    assert_nothing_is_left_but_one_cancellation(&stage, ReadinessCancellation::LeftByTheDaemon);
}

#[tokio::test]
async fn a_project_taken_out_of_the_config_ends_its_check_and_loses_the_copies() {
    let stage = ReadinessStage::new();
    stage.tasks.write_project_config(SETUP_AND_TEARDOWN);
    stage.describe_the_gate(&["hang"]);
    let mut client = client_with_the_project(&stage.tasks).await;
    let traces_before = stage.traces();
    soon(client.check_project(PROJECT)).await.unwrap();
    let processes = stage.processes_of_the_hanging_command();
    let config_with_the_project = stage.tasks.stage.shared_config();

    stage.tasks.stage.write_shared_config("");
    accept_the_changed_files(&mut client).await;
    stage.wait_for_the_end_of(processes);
    wait_until("the removal of the copies", || {
        stage.copies_on_the_disk().is_empty()
    });
    assert!(soon(client.list_projects()).await.unwrap().is_empty());
    write(
        &stage.tasks.stage.shared_config_file(),
        &config_with_the_project,
    );
    assert_eq!(soon(client.list_projects()).await.unwrap().len(), 1);
    stage.wait_for(1, "readiness_cancelled");

    stage.wait_for_the_note("teardown in web-check-first");
    assert_nothing_is_left_but_one_cancellation(&stage, ReadinessCancellation::LeftByTheDaemon);
    assert_eq!(stage.traces(), traces_before);
}
