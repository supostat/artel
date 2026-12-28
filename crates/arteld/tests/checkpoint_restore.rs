mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;
use std::path::Path;

use artel_proto::{
    EventKind, OperatorClient, ReasonToLeaveTheStack, Restoration, RestorePoint, StackFate,
    TaskAddress,
};
use daemon_stage::git;
use task_client::{client_with_the_project, created_task, refusal_of, soon};
use task_stage::{TaskStage, events_named, names_of};

const STEP_WITH_A_RED_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Write the notes."
gate = ["test -f done.txt"]
base_gate = false
"#;

const STEP_WITHOUT_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Hold the turn."
"#;

fn stage_with(scenario: &str, steps: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.write_workflow("feature", steps);
    stage
}

async fn task_after_its_second_turn(stage: &TaskStage, client: &mut OperatorClient) -> TaskAddress {
    let task = created_task(client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with_attention(2, "no_ready_signal");
    task
}

fn last_commit_of(copy: &Path) -> String {
    git(copy, &["log", "--max-count=1", "--format=%s"])
}

fn uncommitted_changes_of(copy: &Path) -> String {
    git(copy, &["status", "--porcelain"])
}

#[tokio::test]
async fn every_turn_has_a_restore_point_saved_right_before_it() {
    let stage = stage_with("committed-work", STEP_WITH_A_RED_GATE);
    let mut client = client_with_the_project(&stage).await;

    task_after_its_second_turn(&stage, &mut client).await;
    let events = stage.events_of_the_task();

    let names = names_of(&events);
    let repository = stage.repository();
    let saved_before = |turn: u64| {
        let reference = format!("refs/checkpoints/1/{turn}");
        EventKind::CheckpointSaved {
            commit: Some(git(&repository, &["rev-parse", &reference])),
            reference,
        }
    };
    let turns_and_points: Vec<(Option<u64>, &EventKind)> =
        events_named(&events, "checkpoint_saved")
            .into_iter()
            .map(|event| (event.occurrence.turn, &event.occurrence.kind))
            .collect();
    assert_eq!(
        turns_and_points,
        [(Some(1), &saved_before(1)), (Some(2), &saved_before(2)),]
    );
    for (position, name) in names.iter().enumerate() {
        if name == "turn_started" {
            assert_eq!(names[position - 1], "checkpoint_saved");
        }
    }
    assert_eq!(
        git(
            &repository,
            &[
                "log",
                "--max-count=1",
                "--format=%s",
                "refs/checkpoints/1/1^"
            ]
        ),
        "Start the project"
    );
    assert_eq!(
        git(
            &repository,
            &[
                "log",
                "--max-count=1",
                "--format=%s",
                "refs/checkpoints/1/2^"
            ]
        ),
        "Add the notes"
    );
}

#[tokio::test]
async fn restore_to_a_turn_returns_the_files_and_the_branch_and_the_point_before_the_restore_gives_the_work_back()
 {
    let stage = stage_with("committed-work", STEP_WITH_A_RED_GATE);
    let mut client = client_with_the_project(&stage).await;
    let task = task_after_its_second_turn(&stage, &mut client).await;
    let copy = stage.copy_directory();
    assert_eq!(
        fs::read_to_string(copy.join("notes.txt")).unwrap(),
        "second\n"
    );
    assert_eq!(last_commit_of(&copy), "Rewrite the notes");
    assert_eq!(uncommitted_changes_of(&copy), "?? extra.txt");

    let to_the_second_turn = soon(client.restore_task(&task, RestorePoint::BeforeTurn(2)))
        .await
        .unwrap();

    let events = stage.events_of_the_task();
    let [.., checkpoint_saved, checkpoint_restored] = events.as_slice() else {
        panic!("the restore wrote two events: {:#?}", names_of(&events));
    };
    let saving_event = checkpoint_saved.sequence_number;
    assert_eq!(
        to_the_second_turn,
        Restoration {
            restored: "refs/checkpoints/1/2".to_owned(),
            saved_before_the_restore: format!("refs/checkpoints/1/before-restore-{saving_event}"),
            saving_event,
            stack: Some(StackFate::LeftAsItWas {
                reason: ReasonToLeaveTheStack::NeverSavedByTheTask,
            }),
        }
    );
    assert_eq!(
        checkpoint_saved.occurrence.kind,
        EventKind::CheckpointSaved {
            reference: format!("refs/checkpoints/1/before-restore-{saving_event}"),
            commit: Some(git(
                &copy,
                &[
                    "rev-parse",
                    &format!("refs/checkpoints/1/before-restore-{saving_event}")
                ]
            )),
        }
    );
    assert_eq!(
        checkpoint_restored.occurrence.kind,
        EventKind::CheckpointRestored {
            reference: "refs/checkpoints/1/2".to_owned()
        }
    );
    assert_eq!(
        fs::read_to_string(copy.join("notes.txt")).unwrap(),
        "first\n"
    );
    assert!(!copy.join("extra.txt").exists());
    assert_eq!(last_commit_of(&copy), "Add the notes");
    assert_eq!(uncommitted_changes_of(&copy), "");
    assert_eq!(
        git(&copy, &["branch", "--show-current"]),
        "task/1-add-the-cursor"
    );

    let to_the_point_before_the_restore =
        soon(client.restore_task(&task, RestorePoint::BeforeRestore(saving_event)))
            .await
            .unwrap();

    assert_eq!(
        to_the_point_before_the_restore.restored,
        format!("refs/checkpoints/1/before-restore-{saving_event}")
    );
    assert_eq!(
        fs::read_to_string(copy.join("notes.txt")).unwrap(),
        "second\n"
    );
    assert_eq!(
        fs::read_to_string(copy.join("extra.txt")).unwrap(),
        "extra\n"
    );
    assert_eq!(last_commit_of(&copy), "Rewrite the notes");
    assert_eq!(uncommitted_changes_of(&copy), "?? extra.txt");
    assert_eq!(
        git(&copy, &["branch", "--show-current"]),
        "task/1-add-the-cursor"
    );
}

#[tokio::test]
async fn restore_brings_a_copy_left_on_another_branch_back_to_the_branch_of_the_task() {
    let stage = stage_with("committed-work", STEP_WITH_A_RED_GATE);
    let mut client = client_with_the_project(&stage).await;
    let task = task_after_its_second_turn(&stage, &mut client).await;
    let copy = stage.copy_directory();
    git(&copy, &["switch", "--quiet", "--create", "side"]);

    soon(client.restore_task(&task, RestorePoint::BeforeTurn(2)))
        .await
        .unwrap();

    assert_eq!(
        git(&copy, &["branch", "--show-current"]),
        "task/1-add-the-cursor"
    );
    assert_eq!(last_commit_of(&copy), "Add the notes");
    assert_eq!(
        git(&copy, &["log", "--max-count=1", "--format=%s", "side"]),
        "Rewrite the notes"
    );
}

#[tokio::test]
async fn restore_to_a_point_that_was_never_saved_is_refused_and_changes_nothing() {
    let stage = stage_with("committed-work", STEP_WITH_A_RED_GATE);
    let mut client = client_with_the_project(&stage).await;
    let task = task_after_its_second_turn(&stage, &mut client).await;
    let events_before = stage.events_of_the_task();

    assert_eq!(
        refusal_of(soon(client.restore_task(&task, RestorePoint::BeforeTurn(9))).await),
        "checkpoint refs/checkpoints/1/9 does not exist"
    );
    assert_eq!(
        refusal_of(soon(client.restore_task(&task, RestorePoint::BeforeRestore(3))).await),
        "checkpoint refs/checkpoints/1/before-restore-3 does not exist"
    );
    assert_eq!(stage.events_of_the_task(), events_before);
    assert_eq!(
        git(
            &stage.repository(),
            &["for-each-ref", "--format=%(refname)", "refs/checkpoints"]
        ),
        "refs/checkpoints/1/1\nrefs/checkpoints/1/2"
    );
}

#[tokio::test]
async fn restore_is_refused_while_a_turn_runs() {
    let stage = stage_with("hold", STEP_WITHOUT_A_GATE);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with(1, "turn_started");

    assert_eq!(
        refusal_of(soon(client.restore_task(&task, RestorePoint::BeforeTurn(1))).await),
        "task web/1 runs a turn, a gate or a script of its copy now: stop it or wait"
    );
    soon(client.abandon_task(&task)).await.unwrap();
    stage.events_with(2, "copy_script_finished");
    assert_eq!(
        refusal_of(soon(client.restore_task(&task, RestorePoint::BeforeTurn(1))).await),
        "task 1 is closed"
    );
}
