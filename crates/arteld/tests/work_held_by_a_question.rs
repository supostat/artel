mod daemon_stage;
mod readiness_stage;
mod repository_traces;
mod task_client;
mod task_stage;

use std::fs;
use std::thread;
use std::time::Duration;

use artel_proto::{
    ClientError, Event, ListedTask, MessageDelivery, OperatorClient, ReviewRemark, TaskAddress,
    TaskOutcome,
};
use readiness_stage::ReadinessStage;
use task_client::{
    accept_the_changed_files, answer_about_the_files, client_with_the_project, created_task,
    question_about_the_files, refusal_of, soon, step_of,
};
use task_stage::{
    PROJECT, SCRIPTED_AGENT, TASK_TITLE, TaskStage, attentions_raised, events_named, names_of,
    wait_until,
};

const LONG_ENOUGH_FOR_WORK_TO_START: Duration = Duration::from_secs(1);
const LONGER_GATE: &str = "[gate]\ntimeout = \"5m\"\n";
const NEIGHBOUR: &str = "docs";
const TEMPLATE_OF_EVERY_PROJECT: &str = "workflows/another.toml";
const REFUSAL_OF_NEW_WORK: &str = "project `web` starts no new work until you answer about the \
                                   changed files with settings: look at them with \
                                   `artel attention list`";

const PLAN_THEN_IMPLEMENT: &str = r#"
[[step]]
id = "plan"
instruction = "Write the plan."

[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const PLAN_WITH_A_GATE: &str = r#"
[[step]]
id = "plan"
instruction = "Write the plan."
gate = ["true"]
base_gate = false
"#;

const STEP_THE_HUMAN_APPROVES: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
approve = true
"#;

const APPROVED_PLAN_THEN_IMPLEMENT: &str = r#"
[[step]]
id = "plan"
instruction = "Write the plan."
approve = true

[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

async fn stage_with_a_task(
    scenario: &str,
    steps: &str,
) -> (TaskStage, OperatorClient, TaskAddress) {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.write_workflow("feature", steps);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    (stage, client, task)
}

async fn stage_with_a_running_turn(steps: &str) -> (TaskStage, OperatorClient, TaskAddress) {
    let (stage, client, task) = stage_with_a_task("turn-until-a-file", steps).await;
    stage.events_with(1, "tool_call");
    (stage, client, task)
}

fn let_the_turn_end(stage: &TaskStage) {
    fs::write(stage.copy_directory().join("turn-may-end"), "").unwrap();
}

async fn change_the_settings_of_the_project(stage: &TaskStage, client: &mut OperatorClient) {
    stage.write_project_config(LONGER_GATE);
    assert!(question_about_the_files(client).await.is_some());
}

fn remove_from_the_data_directory(stage: &TaskStage, path: &str) {
    fs::remove_file(stage.stage.data_directory().join(path)).unwrap();
}

fn names_of_the_task_after_a_while(stage: &TaskStage) -> Vec<String> {
    thread::sleep(LONG_ENOUGH_FOR_WORK_TO_START);
    names_of(&stage.events_of_the_task())
}

fn turns_started_in(events: &[Event]) -> usize {
    events_named(events, "turn_started").len()
}

async fn waits_for_the_answer(client: &mut OperatorClient, task: &TaskAddress) -> bool {
    soon(client.show_task(task))
        .await
        .unwrap()
        .waits_for_an_answer_about_files
}

async fn task_created_in(
    client: &mut OperatorClient,
    project: &str,
) -> Result<ListedTask, ClientError> {
    soon(client.create_task(project, "feature", TASK_TITLE, None)).await
}

#[tokio::test]
async fn running_turn_ends_with_its_result_and_the_next_one_waits_for_the_accepted_files() {
    let (stage, mut client, task) = stage_with_a_running_turn(PLAN_THEN_IMPLEMENT).await;
    let waited_before_the_question = waits_for_the_answer(&mut client, &task).await;

    change_the_settings_of_the_project(&stage, &mut client).await;
    let_the_turn_end(&stage);
    stage.events_with(2, "step_entered");
    let names_before_the_answer = names_of_the_task_after_a_while(&stage);
    let waited_before_the_answer = waits_for_the_answer(&mut client, &task).await;
    accept_the_changed_files(&mut client).await;
    let waited_after_the_answer = waits_for_the_answer(&mut client, &task).await;
    let events = stage.events_with(1, "task_closed");

    assert!(
        names_before_the_answer
            .ends_with(&["turn_ended", "step_passed", "step_entered"].map(str::to_owned)),
        "{names_before_the_answer:#?}"
    );
    assert_eq!(
        [
            waited_before_the_question,
            waited_before_the_answer,
            waited_after_the_answer
        ],
        [false, true, false]
    );
    assert_eq!(turns_started_in(&events), 2);
}

#[tokio::test]
async fn gate_starts_only_after_the_accepted_files_are_put_back() {
    let (stage, mut client, _task) = stage_with_a_running_turn(PLAN_WITH_A_GATE).await;

    change_the_settings_of_the_project(&stage, &mut client).await;
    let_the_turn_end(&stage);
    stage.events_with(1, "turn_ended");
    let names_before_the_answer = names_of_the_task_after_a_while(&stage);
    answer_about_the_files(&mut client, "revert").await.unwrap();
    let names = names_of(&stage.events_with(1, "task_closed"));

    assert_eq!(names_before_the_answer.last().unwrap(), "turn_ended");
    assert!(names.contains(&"gate_started".to_owned()), "{names:#?}");
}

#[tokio::test]
async fn work_goes_on_when_the_files_come_back_by_themselves() {
    let (stage, mut client, _task) = stage_with_a_running_turn(PLAN_WITH_A_GATE).await;
    change_the_settings_of_the_project(&stage, &mut client).await;
    let_the_turn_end(&stage);
    stage.events_with(1, "turn_ended");
    let names_before_the_return = names_of_the_task_after_a_while(&stage);

    remove_from_the_data_directory(&stage, "projects/web/config.toml");

    stage.events_with(1, "task_closed");
    assert_eq!(names_before_the_return.last().unwrap(), "turn_ended");
}

#[tokio::test]
async fn turn_whose_restore_point_was_being_saved_starts_only_after_the_answer() {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "three_turns");
    stage.write_workflow("feature", PLAN_THEN_IMPLEMENT);
    stage.hold_the_first_checkpoint();
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;
    stage.wait_until_the_first_checkpoint_is_held();

    change_the_settings_of_the_project(&stage, &mut client).await;
    stage.let_the_first_checkpoint_pass();
    let names_before_the_answer = names_of_the_task_after_a_while(&stage);
    accept_the_changed_files(&mut client).await;
    stage.events_with(1, "turn_started");

    assert!(
        !names_before_the_answer.contains(&"turn_started".to_owned()),
        "{names_before_the_answer:#?}"
    );
}

#[tokio::test]
async fn message_for_now_does_not_cut_the_running_turn_short_before_the_answer() {
    let (stage, mut client, task) = stage_with_a_running_turn(PLAN_THEN_IMPLEMENT).await;
    change_the_settings_of_the_project(&stage, &mut client).await;

    soon(client.send_message(&task, "Keep the journal as it is.", MessageDelivery::Now))
        .await
        .unwrap();
    let names_after_the_message = names_of_the_task_after_a_while(&stage);
    let_the_turn_end(&stage);
    stage.events_with(1, "turn_ended");
    accept_the_changed_files(&mut client).await;
    let events = stage.events_with(2, "turn_started");

    assert_eq!(names_after_the_message.last().unwrap(), "message_queued");
    assert_eq!(events_named(&events, "turn_stopped").len(), 0);
    let prompt = stage.prompt_of_turn(SCRIPTED_AGENT, 2);
    assert!(prompt.contains("Keep the journal as it is."), "{prompt}");
}

#[tokio::test]
async fn new_tasks_and_a_readiness_check_are_refused_with_the_reason() {
    let (stage, mut client, closed) =
        stage_with_a_task("step-done-three-times", STEP_THE_HUMAN_APPROVES).await;
    stage.events_with_attention(1, "approval");
    soon(client.abandon_task(&closed)).await.unwrap();
    stage.events_with(1, "task_closed");
    created_task(&mut client, "feature").await;
    stage.events_with_attention(2, "approval");
    change_the_settings_of_the_project(&stage, &mut client).await;
    soon(client.add_remark(ReviewRemark {
        project: closed.project.clone(),
        task: closed.task,
        text: "Name the cursor".to_owned(),
        file: None,
        line: None,
    }))
    .await
    .unwrap();
    let names_before = names_of(&stage.events());

    let refusals = [
        refusal_of(task_created_in(&mut client, PROJECT).await),
        refusal_of(soon(client.reopen_task(&closed, None, false)).await),
        refusal_of(soon(client.check_project(PROJECT)).await),
    ];
    let names_after = names_of(&stage.events());
    accept_the_changed_files(&mut client).await;
    let reopened = soon(client.reopen_task(&closed, None, false))
        .await
        .unwrap();
    let created = task_created_in(&mut client, PROJECT).await.unwrap();
    soon(client.check_project(PROJECT)).await.unwrap();

    assert_eq!(refusals, [REFUSAL_OF_NEW_WORK; 3]);
    assert_eq!(names_after, names_before);
    assert_eq!((reopened.task, created.task), (3, 4));
}

#[tokio::test]
async fn readiness_check_that_runs_already_ends_with_its_report() {
    let stage = ReadinessStage::new();
    stage.describe_the_gate(&["hold gate"]);
    let mut client = client_with_the_project(&stage.tasks).await;
    soon(client.check_project(PROJECT)).await.unwrap();
    stage.wait_for_the_note("hold gate");

    change_the_settings_of_the_project(&stage.tasks, &mut client).await;
    let joined = soon(client.check_project(PROJECT)).await.unwrap();
    stage.release("gate");
    stage.wait_for(1, "readiness_finished");
    let refusal = refusal_of(soon(client.check_project(PROJECT)).await);

    assert!(joined.was_already_running);
    assert_eq!(refusal, REFUSAL_OF_NEW_WORK);
    assert_eq!(stage.cancellations(), []);
}

#[tokio::test]
async fn neighbour_works_until_a_file_of_every_project_changes_and_goes_on_when_it_comes_back() {
    let (stage, mut client, task) =
        stage_with_a_task("step-done-three-times", APPROVED_PLAN_THEN_IMPLEMENT).await;
    stage.events_with_attention(1, "approval");
    let repository = stage.stage.repository("docs-repository");
    soon(client.add_project(NEIGHBOUR, &repository))
        .await
        .unwrap();
    change_the_settings_of_the_project(&stage, &mut client).await;
    let turns_of_the_neighbour = || turns_started_in(&stage.events_of(NEIGHBOUR));

    let created = task_created_in(&mut client, NEIGHBOUR).await.unwrap();
    let neighbour = TaskAddress {
        project: created.project,
        task: created.task,
    };
    wait_until("the approval of the neighbour", || {
        !attentions_raised(&stage.events_of(NEIGHBOUR), "approval").is_empty()
    });
    let neighbour_waited_beside_the_project = waits_for_the_answer(&mut client, &neighbour).await;
    stage
        .stage
        .write_into_data_directory(TEMPLATE_OF_EVERY_PROJECT, "# changed\n");
    let refusal = refusal_of(task_created_in(&mut client, NEIGHBOUR).await);
    for approved in [&task, &neighbour] {
        soon(client.approve_step(approved)).await.unwrap();
    }
    thread::sleep(LONG_ENOUGH_FOR_WORK_TO_START);
    let turns_while_every_project_waits = turns_of_the_neighbour();
    remove_from_the_data_directory(&stage, TEMPLATE_OF_EVERY_PROJECT);
    wait_until("the next turn of the neighbour", || {
        turns_of_the_neighbour() == 2
    });
    let project_waits_still = waits_for_the_answer(&mut client, &task).await;

    assert!(!neighbour_waited_beside_the_project);
    assert_eq!(refusal, REFUSAL_OF_NEW_WORK.replace(PROJECT, NEIGHBOUR));
    assert_eq!(turns_while_every_project_waits, 1);
    assert!(project_waits_still);
    assert_eq!(turns_started_in(&stage.events_of_the_task()), 1);
}

#[tokio::test]
async fn changed_shared_config_holds_every_project() {
    let (stage, mut client, task) =
        stage_with_a_task("step-done-three-times", APPROVED_PLAN_THEN_IMPLEMENT).await;
    stage.events_with_attention(1, "approval");
    let repository = stage.stage.repository("docs-repository");
    soon(client.add_project(NEIGHBOUR, &repository))
        .await
        .unwrap();

    let config = format!("{}# changed\n", stage.stage.shared_config());
    fs::write(stage.stage.shared_config_file(), config).unwrap();
    let mut refusals = Vec::new();
    for project in [PROJECT, NEIGHBOUR] {
        refusals.push(refusal_of(task_created_in(&mut client, project).await));
    }

    assert_eq!(
        refusals,
        [PROJECT, NEIGHBOUR].map(|project| REFUSAL_OF_NEW_WORK.replace(PROJECT, project))
    );
    assert!(waits_for_the_answer(&mut client, &task).await);
}

#[tokio::test]
async fn approval_of_the_last_step_is_taken_at_once_and_the_task_closes_after_the_answer() {
    let (stage, mut client, task) =
        stage_with_a_task("step-done-three-times", STEP_THE_HUMAN_APPROVES).await;
    stage.events_with_attention(1, "approval");
    change_the_settings_of_the_project(&stage, &mut client).await;

    soon(client.approve_step(&task)).await.unwrap();
    let names_before_the_answer = names_of_the_task_after_a_while(&stage);
    let waited_before_the_answer = waits_for_the_answer(&mut client, &task).await;
    accept_the_changed_files(&mut client).await;
    stage.events_with(1, "task_closed");

    assert!(
        names_before_the_answer
            .ends_with(&["step_approved", "attention_resolved"].map(str::to_owned)),
        "{names_before_the_answer:#?}"
    );
    assert!(waited_before_the_answer);
}

#[tokio::test]
async fn human_stops_the_turn_and_abandons_the_task_before_the_answer() {
    let (stage, mut client, task) = stage_with_a_task("hold", PLAN_THEN_IMPLEMENT).await;
    stage.events_with(1, "turn_started");
    change_the_settings_of_the_project(&stage, &mut client).await;

    let stopped = soon(client.stop_task(&task)).await.unwrap();
    stage.events_with(1, "turn_ended");
    let waited_before_the_end = waits_for_the_answer(&mut client, &task).await;
    let abandoned = soon(client.abandon_task(&task)).await.unwrap();
    let names = names_of(&stage.events_with(2, "copy_script_finished"));

    assert_eq!(step_of(&stopped), Some("plan"));
    assert_eq!(abandoned.outcome, Some(TaskOutcome::Abandoned));
    assert_eq!(names.last().unwrap(), "copy_script_finished");
    assert!(waited_before_the_end);
    assert!(!waits_for_the_answer(&mut client, &task).await);
    assert!(question_about_the_files(&mut client).await.is_some());
}
