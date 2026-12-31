mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::{
    AttentionOption, AttentionReason, ChosenAnswer, CopyScript, EventKind, StepProgress,
    TaskOutcome,
};
use daemon_stage::Place;
use task_client::{
    client_with_the_project, created_task, only_attention_item, refusal_of, soon, task_of,
};
use task_stage::{
    PROJECT, SCRIPTED_AGENT, TASK_TITLE, TaskStage, events_named, names_of, process_is_alive,
    wait_until,
};

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const FAILING_SETUP: &str = r#"
[worktree]
setup = ["echo installing", "echo no network >&2; exit 4", "echo never run"]
"#;

fn stage() -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "single_turn");
    stage.write_workflow("feature", ONE_STEP);
    stage
}

fn retry_and_abandon() -> [AttentionOption; 2] {
    [
        AttentionOption {
            id: "retry".to_owned(),
            label: "Prepare the working copy again".to_owned(),
        },
        AttentionOption {
            id: "abandon".to_owned(),
            label: "Abandon the task".to_owned(),
        },
    ]
}

#[tokio::test]
async fn failed_setup_is_shown_to_the_human_with_its_output_and_no_turn_starts() {
    let stage = stage();
    stage.write_project_config(FAILING_SETUP);
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "copy_setup_failed");
    let failure = only_attention_item(&mut client).await;

    assert_eq!(
        names_of(&events),
        [
            "task_created",
            "step_entered",
            "copy_created",
            "copy_script_finished",
            "attention_raised",
        ]
    );
    assert_eq!(
        events[3].occurrence.kind,
        EventKind::CopyScriptFinished {
            script: CopyScript::Setup,
            exit_code: Some(4),
            timed_out: false,
        }
    );
    assert_eq!(failure.reason, AttentionReason::CopySetupFailed);
    assert_eq!(
        failure.question,
        "`setup` of the working copy failed with exit code 4. Run it again or abandon the task?"
    );
    assert_eq!(failure.options, retry_and_abandon());
    assert_eq!(
        failure.output.as_deref(),
        Some("$ echo installing\ninstalling\n$ echo no network >&2; exit 4\nno network\n")
    );
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 0);
    let shown = soon(client.show_task(&task)).await.unwrap();
    assert_eq!((shown.outcome, shown.last_turn), (None, 0));
    assert_eq!(shown.steps[0].progress, StepProgress::Current);
}

#[tokio::test]
async fn answer_retry_runs_setup_again_in_the_same_copy_and_the_first_turn_starts() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage();
    stage.write_project_config(FAILING_SETUP);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "copy_setup_failed");
    let failure = only_attention_item(&mut client).await;

    stage.write_project_config("[worktree]\nsetup = [\"echo installed > installed.txt\"]\n");
    soon(client.answer_attention(
        &task,
        failure.number,
        ChosenAnswer::Option("retry".to_owned()),
    ))
    .await
    .unwrap();
    let events = stage.events_with(1, "turn_ended");

    assert_eq!(events_named(&events, "copy_created").len(), 1);
    let exit_codes_of_setup: Vec<&EventKind> = events_named(&events, "copy_script_finished")
        .into_iter()
        .map(|event| &event.occurrence.kind)
        .collect();
    assert_eq!(
        exit_codes_of_setup,
        [
            &EventKind::CopyScriptFinished {
                script: CopyScript::Setup,
                exit_code: Some(4),
                timed_out: false,
            },
            &EventKind::CopyScriptFinished {
                script: CopyScript::Setup,
                exit_code: Some(0),
                timed_out: false,
            },
        ]
    );
    assert_eq!(
        fs::read_to_string(stage.copy_directory().join("installed.txt")).unwrap(),
        "installed\n"
    );
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 1);
}

#[tokio::test]
async fn task_is_refused_while_the_settings_of_its_copy_are_wrong() {
    let stage = stage();
    stage.write_project_config("[worktree]\nbranch = \"task/{slug}\"\n");
    let mut client = client_with_the_project(&stage).await;

    let refusal = refusal_of(soon(client.create_task(PROJECT, "feature", TASK_TITLE, None)).await);

    assert!(
        refusal.contains("field `worktree.branch` must be a branch name with {number} in it"),
        "the refusal does not name the field: {refusal}"
    );
    assert_eq!(names_of(&stage.events_of_the_task()), Vec::<String>::new());
}

#[tokio::test]
async fn copy_that_cannot_be_created_is_shown_with_the_reason_and_can_be_abandoned() {
    let stage = stage();
    stage.write_project_config("[worktree]\nshare = [\"node_modules\"]\n");
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "copy_setup_failed");
    let failure = only_attention_item(&mut client).await;

    assert_eq!(events_named(&events, "copy_created"), Vec::<&_>::new());
    assert_eq!(
        failure.question,
        "The working copy could not be prepared. Try again or abandon the task?"
    );
    assert_eq!(failure.options, retry_and_abandon());
    assert_eq!(
        failure.output,
        Some(format!(
            "the working copy could not be created: `node_modules` of `worktree.share` \
             is missing in the repository {}",
            stage.repository().display()
        ))
    );

    let abandoned = soon(client.answer_attention(
        &task,
        failure.number,
        ChosenAnswer::Option("abandon".to_owned()),
    ))
    .await
    .unwrap();
    let events = stage.events_with(2, "copy_script_finished");

    assert_eq!(task_of(abandoned).outcome, Some(TaskOutcome::Abandoned));
    let teardown = events.last().unwrap();
    assert_eq!(
        teardown.occurrence.kind,
        EventKind::CopyScriptFinished {
            script: CopyScript::Teardown,
            exit_code: None,
            timed_out: false,
        }
    );
    assert_eq!(
        stage.body_text(teardown),
        "teardown could not run: task 1 has no working copy"
    );
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 0);
}

#[tokio::test]
async fn task_abandoned_while_setup_runs_still_folds_its_copy() {
    let stage = stage();
    stage.write_project_config(&format!(
        "[worktree]\nsetup = [\"sleep 1; echo prepared\"]\nteardown = [\"echo folded > {}\"]\n",
        stage.root().join("teardown.log").display()
    ));
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    let abandoned = soon(client.abandon_task(&task)).await.unwrap();
    let events = stage.events_with(2, "copy_script_finished");

    assert_eq!(abandoned.outcome, Some(TaskOutcome::Abandoned));
    assert_eq!(
        names_of(&events),
        [
            "task_created",
            "step_entered",
            "task_closed",
            "copy_created",
            "copy_script_finished",
            "copy_script_finished",
        ]
    );
    assert_eq!(
        fs::read_to_string(stage.root().join("teardown.log")).unwrap(),
        "folded\n"
    );
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 0);
}

fn stage_with_endless_setup() -> TaskStage {
    let stage = stage();
    stage.write_project_config(&format!(
        "[worktree]\nsetup = [\"echo $$ > {}; sleep 600; true\", \"echo never run\"]\nteardown = [\"echo folded\"]\n",
        stage.root().join("setup.pid").display()
    ));
    stage
}

fn shell_of_the_setup(stage: &TaskStage) -> u32 {
    let pid_file = stage.root().join("setup.pid");
    wait_until("the setup to start", || {
        fs::read_to_string(&pid_file).is_ok_and(|written| written.ends_with('\n'))
    });
    fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

#[tokio::test]
async fn setup_that_does_not_end_is_stopped_when_its_task_is_abandoned() {
    let stage = stage_with_endless_setup();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    let shell = shell_of_the_setup(&stage);
    assert!(process_is_alive(shell));

    soon(client.abandon_task(&task)).await.unwrap();
    let events = stage.events_with(2, "copy_script_finished");

    assert!(!process_is_alive(shell));
    let scripts: Vec<&EventKind> = events_named(&events, "copy_script_finished")
        .into_iter()
        .map(|event| &event.occurrence.kind)
        .collect();
    assert_eq!(
        scripts,
        [
            &EventKind::CopyScriptFinished {
                script: CopyScript::Setup,
                exit_code: None,
                timed_out: false,
            },
            &EventKind::CopyScriptFinished {
                script: CopyScript::Teardown,
                exit_code: Some(0),
                timed_out: false,
            },
        ]
    );
}

#[tokio::test]
async fn setup_does_not_outlive_the_daemon() {
    let mut stage = stage_with_endless_setup();
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;
    let shell = shell_of_the_setup(&stage);

    stage.stop_daemon();

    wait_until("the setup to end", || !process_is_alive(shell));
}

#[tokio::test]
async fn task_whose_setup_the_restart_interrupted_goes_on_in_the_same_copy() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let mut stage = stage_with_endless_setup();
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;
    shell_of_the_setup(&stage);
    assert!(events_named(&stage.events_of_the_task(), "copy_created").is_empty());

    stage.stop_daemon();
    stage.write_project_config("[worktree]\nsetup = [\"echo installed > installed.txt\"]\n");
    stage.start_daemon_again();
    let events = stage.events_with(1, "turn_ended");

    assert_eq!(events_named(&events, "copy_created").len(), 1);
    assert_eq!(
        fs::read_to_string(stage.copy_directory().join("installed.txt")).unwrap(),
        "installed\n"
    );
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 1);
}
