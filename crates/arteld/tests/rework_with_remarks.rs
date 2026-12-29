mod daemon_stage;
mod task_client;
mod task_stage;

use artel_proto::{
    ChosenAnswer, EventKind, OperatorClient, ReviewRemark, TaskAddress, TaskOutcome, WrittenRemark,
};
use task_client::{client_with_the_project, created_task, only_attention_item, refusal_of, soon};
use task_stage::{PROJECT, SCRIPTED_AGENT, TaskStage, events_named, names_of};

const IMPLEMENT_THEN_DESCRIBE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."

[[step]]
id = "describe"
instruction = "Describe what you did."
approve = true
on_fail = "implement"
"#;

fn stage() -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "rework");
    stage.write_workflow("feature", IMPLEMENT_THEN_DESCRIBE);
    stage
}

fn remark(text: &str, file: Option<&str>, line: Option<u32>) -> ReviewRemark {
    ReviewRemark {
        project: PROJECT.to_owned(),
        task: 1,
        text: text.to_owned(),
        file: file.map(str::to_owned),
        line,
    }
}

async fn task_with_its_second_step_under_review(
    stage: &TaskStage,
    client: &mut OperatorClient,
) -> TaskAddress {
    let task = created_task(client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with_attention(2, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with_attention(1, "approval");
    task
}

async fn add_three_remarks(client: &mut OperatorClient) {
    for remark_of_the_human in [
        remark("Name the cursor", Some("feature.txt"), Some(1)),
        remark("Mention the cursor", Some("README.md"), None),
        remark("Keep it short", None, None),
    ] {
        soon(client.add_remark(remark_of_the_human)).await.unwrap();
    }
}

#[tokio::test]
async fn rejection_with_three_remarks_reaches_the_agent_as_one_turn_on_the_return_step() {
    let stage = stage();
    let mut client = client_with_the_project(&stage).await;
    let task = task_with_its_second_step_under_review(&stage, &mut client).await;

    add_three_remarks(&mut client).await;
    let rejected = soon(client.reject_step(&task)).await.unwrap();
    let events = stage.events_with_attention(3, "no_ready_signal");

    assert_eq!(rejected.step.as_deref(), Some("implement"));
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 3),
        "The human rejected step `describe`, the task is back on step `implement`.\n\n\
         Remarks:\n\
         1. feature.txt:1: Name the cursor\n\
         2. README.md: Mention the cursor\n\
         3. Keep it short\n\n\
         Task: Add the cursor\n\n\
         Implement the feature."
    );
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 3);
    let remarks: Vec<&EventKind> = events_named(&events, "remark_added")
        .into_iter()
        .map(|event| &event.occurrence.kind)
        .collect();
    assert_eq!(
        remarks,
        [
            &EventKind::RemarkAdded(WrittenRemark {
                text: "Name the cursor".to_owned(),
                file: Some("feature.txt".to_owned()),
                line: Some(1),
            }),
            &EventKind::RemarkAdded(WrittenRemark {
                text: "Mention the cursor".to_owned(),
                file: Some("README.md".to_owned()),
                line: None,
            }),
            &EventKind::RemarkAdded(WrittenRemark {
                text: "Keep it short".to_owned(),
                file: None,
                line: None,
            }),
        ]
    );
    let [step_returned] = events_named(&events, "step_returned")[..] else {
        panic!("the step returned once: {:#?}", names_of(&events));
    };
    assert_eq!(
        step_returned.occurrence.kind,
        EventKind::StepReturned {
            to: "implement".to_owned()
        }
    );
    let turns_after_the_return: Vec<(Option<u64>, Option<&str>)> =
        events_named(&events, "turn_started")
            .into_iter()
            .filter(|turn_started| turn_started.sequence_number > step_returned.sequence_number)
            .map(|turn_started| {
                (
                    turn_started.occurrence.turn,
                    turn_started.occurrence.step.as_deref(),
                )
            })
            .collect();
    assert_eq!(turns_after_the_return, [(Some(3), Some("implement"))]);
}

#[tokio::test]
async fn reworked_task_passes_its_steps_again_and_closes_on_the_approval() {
    let stage = stage();
    let mut client = client_with_the_project(&stage).await;
    let task = task_with_its_second_step_under_review(&stage, &mut client).await;
    add_three_remarks(&mut client).await;
    soon(client.reject_step(&task)).await.unwrap();
    stage.events_with_attention(3, "no_ready_signal");

    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with_attention(4, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with_attention(2, "approval");
    let approval = only_attention_item(&mut client).await;
    let approved = soon(client.answer_attention(
        &task,
        approval.number,
        ChosenAnswer::Option("approve".to_owned()),
    ))
    .await
    .unwrap();
    stage.events_with(2, "copy_script_finished");
    let shown = soon(client.show_task(&task)).await.unwrap();

    assert_eq!(
        approved.and_then(|task| task.step).as_deref(),
        Some("describe")
    );
    assert_eq!(shown.outcome, Some(TaskOutcome::Done));
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 4),
        "Task: Add the cursor\n\nDescribe what you did."
    );
    assert_eq!(soon(client.list_attention()).await.unwrap(), []);
}

#[tokio::test]
async fn remark_is_refused_without_a_step_under_review_or_with_a_line_of_no_file() {
    let stage = stage();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");

    assert_eq!(
        refusal_of(soon(client.add_remark(remark("Too early", None, None))).await),
        "task 1 has no step under review now"
    );
    assert_eq!(
        refusal_of(soon(client.add_remark(remark("Where?", None, Some(3)))).await),
        "a remark names line 3 without the file the line is in"
    );
    assert_eq!(
        refusal_of(soon(client.reject_step(&task)).await),
        "task 1 has no step under review now"
    );
    let events = stage.events_of_the_task();
    assert_eq!(events_named(&events, "remark_added"), Vec::<&_>::new());
}
