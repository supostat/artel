mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::{EventKind, ListedCopy, OperatorClient, TaskAddress, TaskOutcome};
use daemon_stage::git;
use task_client::{client_with_the_project, created_task, refusal_of, soon};
use task_stage::{PROJECT, TaskStage, events_named, names_of};

const STEP_WITHOUT_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const BRANCH_OF_THE_TASK: &str = "task/1-add-the-cursor";

fn stage() -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "three_turns");
    stage.write_workflow("feature", STEP_WITHOUT_A_GATE);
    stage
}

async fn closed_task(stage: &TaskStage, client: &mut OperatorClient) -> TaskAddress {
    let task = created_task(client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with(2, "copy_script_finished");
    task
}

fn copy_of_the_closed_task(stage: &TaskStage, uncommitted_changes: bool) -> ListedCopy {
    ListedCopy {
        project: PROJECT.to_owned(),
        task: 1,
        directory: stage.copy_directory().display().to_string(),
        branch: Some(BRANCH_OF_THE_TASK.to_owned()),
        uncommitted_changes,
        outcome: Some(TaskOutcome::Done),
        removal_date: None,
        kept_because: None,
    }
}

#[tokio::test]
async fn copy_of_a_closed_task_is_removed_and_its_branch_stays() {
    let stage = stage();
    let mut client = client_with_the_project(&stage).await;
    let task = closed_task(&stage, &mut client).await;
    let copy_directory = stage.copy_directory();

    let copies_before = soon(client.list_copies(PROJECT)).await.unwrap();
    let removed = soon(client.remove_copy(&task, false)).await.unwrap();
    let events = stage.events_with(1, "copy_removed");
    let copies_after = soon(client.list_copies(PROJECT)).await.unwrap();
    let shown = soon(client.show_task(&task)).await.unwrap();
    let removed_again = soon(client.remove_copy(&task, false)).await;

    let clean_copy = copy_of_the_closed_task(&stage, false);
    assert_eq!(copies_before, std::slice::from_ref(&clean_copy));
    assert_eq!(removed, clean_copy);
    assert!(!copy_directory.exists());
    assert_eq!(
        git(
            &stage.repository(),
            &[
                "branch",
                "--list",
                "--format=%(refname:short)",
                BRANCH_OF_THE_TASK
            ]
        ),
        BRANCH_OF_THE_TASK
    );
    assert_eq!(copies_after, []);
    let [copy_removed] = events_named(&events, "copy_removed")[..] else {
        panic!("the copy was removed once: {:#?}", names_of(&events));
    };
    assert_eq!(
        (copy_removed.occurrence.task, &copy_removed.occurrence.kind),
        (
            Some(1),
            &EventKind::CopyRemoved {
                directory: clean_copy.directory.clone(),
                after_days: None,
                checkpoint: None,
            }
        )
    );
    assert_eq!(shown.copy, None);
    assert_eq!(shown.outcome, Some(TaskOutcome::Done));
    assert_eq!(refusal_of(removed_again), "task web/1 has no working copy");
}

#[tokio::test]
async fn copy_with_uncommitted_changes_is_removed_only_after_a_confirmation() {
    let stage = stage();
    let mut client = client_with_the_project(&stage).await;
    let task = closed_task(&stage, &mut client).await;
    let copy_directory = stage.copy_directory();
    fs::write(copy_directory.join("draft.txt"), "not committed\n").unwrap();

    let copies = soon(client.list_copies(PROJECT)).await.unwrap();
    let removal_without_a_confirmation = soon(client.remove_copy(&task, false)).await;
    let draft_after_the_refusal = fs::read_to_string(copy_directory.join("draft.txt"));
    let events_after_the_refusal = stage.events_of_the_task();
    let removed = soon(client.remove_copy(&task, true)).await.unwrap();

    let copy_with_changes = copy_of_the_closed_task(&stage, true);
    assert_eq!(copies, std::slice::from_ref(&copy_with_changes));
    assert_eq!(
        refusal_of(removal_without_a_confirmation),
        "the working copy of task web/1 holds uncommitted changes: \
         confirm that they may be discarded with the copy"
    );
    assert_eq!(draft_after_the_refusal.unwrap(), "not committed\n");
    assert_eq!(
        events_named(&events_after_the_refusal, "copy_removed"),
        Vec::<&_>::new()
    );
    assert_eq!(removed, copy_with_changes);
    assert!(!copy_directory.exists());
    assert_eq!(
        git(
            &stage.repository(),
            &[
                "branch",
                "--list",
                "--format=%(refname:short)",
                BRANCH_OF_THE_TASK
            ]
        ),
        BRANCH_OF_THE_TASK
    );
}

#[tokio::test]
async fn copy_of_an_open_task_stays_even_with_a_confirmation() {
    let stage = stage();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");

    let removal = soon(client.remove_copy(&task, true)).await;
    let copies = soon(client.list_copies(PROJECT)).await.unwrap();
    let copies_of_a_missing_project = soon(client.list_copies("ghost")).await;

    assert_eq!(
        refusal_of(removal),
        "task web/1 is not closed: its working copy is still in use"
    );
    assert!(stage.copy_directory().exists());
    assert_eq!(
        copies,
        [ListedCopy {
            outcome: None,
            ..copy_of_the_closed_task(&stage, false)
        }]
    );
    assert_eq!(
        refusal_of(copies_of_a_missing_project),
        "project `ghost` is not registered"
    );
}
