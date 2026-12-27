mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::{
    AttentionReason, ChosenAnswer, EventKind, GateState, ListedTask, StepMode, StepProgress,
    TaskAddress, TaskOutcome,
};
use daemon_stage::git;
use task_client::{client_with_the_project, created_task, only_attention_item, refusal_of, soon};
use task_stage::{PROJECT, SCRIPTED_AGENT, TASK_TITLE, TaskStage, events_named, names_of};

const PLAN_THEN_IMPLEMENT: &str = r#"
[[step]]
id = "plan"
instruction = "Write the plan into PLAN.md."
approve = true

[[step]]
id = "implement"
instruction = "Implement the plan."
gate = ["test -f PLAN.md", "test -f feature.txt"]
base_gate = false
"#;

const PLAN_THEN_REVIEW_BY_ANOTHER_ROLE: &str = r#"
[[step]]
id = "plan"
instruction = "Write the plan into PLAN.md."

[[step]]
id = "review"
instruction = "Implement the plan."
role = "review"
"#;

const PLAN_AND_FINISH_BY_ONE_ROLE_WITH_A_REVIEW_BETWEEN: &str = r#"
[[step]]
id = "plan"
instruction = "Write the plan into PLAN.md."

[[step]]
id = "review"
instruction = "Review the plan."
role = "review"

[[step]]
id = "finish"
instruction = "Finish the plan."
"#;

fn stage_with(scenario: &str) -> TaskStage {
    TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario)
}

#[tokio::test]
async fn task_of_two_steps_passes_with_the_ready_signals_of_the_human() {
    let stage = stage_with("green-gate");
    stage.write_workflow("feature", PLAN_THEN_IMPLEMENT);
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    assert_eq!(task.to_string(), "web/1");
    stage.events_with_attention(1, "no_ready_signal");
    let after_the_first_signal = soon(client.signal_ready(&task)).await.unwrap();
    assert_eq!(after_the_first_signal.step.as_deref(), Some("plan"));
    stage.events_with_attention(1, "approval");
    let approval = only_attention_item(&mut client).await;
    assert_eq!(approval.reason, AttentionReason::Approval);
    assert_eq!(approval.question, "Approve step `plan`?");
    soon(client.approve_step(&task)).await.unwrap();
    stage.events_with_attention(2, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(2, "copy_script_finished");

    assert_eq!(
        names_of(&events),
        [
            "task_created",
            "step_entered",
            "copy_created",
            "copy_script_finished",
            "agent_started",
            "agent_capabilities",
            "session_opened",
            "checkpoint_saved",
            "turn_started",
            "tool_call",
            "agent_message",
            "turn_ended",
            "attention_raised",
            "ready_signalled",
            "attention_resolved",
            "branch_checked",
            "attention_raised",
            "step_approved",
            "attention_resolved",
            "step_passed",
            "step_entered",
            "checkpoint_saved",
            "turn_started",
            "tool_call",
            "tool_call",
            "agent_message",
            "turn_ended",
            "attention_raised",
            "ready_signalled",
            "attention_resolved",
            "branch_checked",
            "gate_started",
            "gate_command_finished",
            "gate_started",
            "gate_command_finished",
            "gate_finished",
            "step_checked",
            "step_passed",
            "task_closed",
            "copy_script_finished",
        ]
    );
    let copy = stage.copy_directory();
    assert_eq!(
        fs::read_to_string(copy.join("PLAN.md")).unwrap(),
        "1. Keep a cursor per subscriber\n"
    );
    assert_eq!(
        fs::read_to_string(copy.join("feature.txt")).unwrap(),
        "cursor\n"
    );
    assert!(events.iter().all(|event| {
        event.occurrence.task == Some(1) && event.occurrence.config_revision.is_some()
    }));
    let shown = soon(client.show_task(&task)).await.unwrap();
    assert_eq!(shown.title, TASK_TITLE);
    assert_eq!(shown.workflow, "feature");
    assert_eq!(shown.outcome, Some(TaskOutcome::Done));
    assert_eq!(shown.last_turn, 2);
    assert_eq!(shown.stalled, None);
    let shown_copy = shown.copy.unwrap();
    assert_eq!(shown_copy.directory, copy.to_str().unwrap());
    assert_eq!(shown_copy.branch, "task/1-add-the-cursor");
    assert_eq!(
        shown_copy.base,
        daemon_stage::git(&stage.repository(), &["rev-parse", "main"])
    );
    let [plan, implement] = shown.steps.as_slice() else {
        panic!("steps: {:#?}", shown.steps);
    };
    assert_eq!(
        (plan.id.as_str(), plan.mode, plan.progress, &plan.gate),
        ("plan", StepMode::Auto, StepProgress::Passed, &None)
    );
    assert_eq!(
        (implement.id.as_str(), implement.mode, implement.progress),
        ("implement", StepMode::Auto, StepProgress::Passed)
    );
    let gate = implement.gate.as_ref().unwrap();
    assert_eq!(gate.commands, ["test -f PLAN.md", "test -f feature.txt"]);
    assert_eq!((gate.state, gate.attempt), (GateState::Passed, Some(1)));
}

#[tokio::test]
async fn every_event_of_a_turn_names_the_step_the_role_and_the_agent() {
    let stage = stage_with("green-gate");
    stage.write_workflow("feature", PLAN_THEN_IMPLEMENT);
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with(1, "turn_ended");

    for kind_name in [
        "agent_started",
        "turn_started",
        "tool_call",
        "agent_message",
        "turn_ended",
    ] {
        let [event] = events_named(&events, kind_name)[..] else {
            panic!("`{kind_name}` is written once: {:#?}", names_of(&events));
        };
        let occurrence = &event.occurrence;
        assert_eq!(occurrence.step.as_deref(), Some("plan"), "{kind_name}");
        assert_eq!(occurrence.role.as_deref(), Some("implement"), "{kind_name}");
        assert_eq!(
            occurrence.agent.as_deref(),
            Some(SCRIPTED_AGENT),
            "{kind_name}"
        );
    }
    let [session_opened] = events_named(&events, "session_opened")[..] else {
        panic!("one session is opened: {:#?}", names_of(&events));
    };
    assert_eq!(session_opened.occurrence.role.as_deref(), Some("implement"));
    assert_eq!(
        session_opened.occurrence.agent.as_deref(),
        Some(SCRIPTED_AGENT)
    );
    let [checkpoint_saved] = events_named(&events, "checkpoint_saved")[..] else {
        panic!("one restore point is saved: {:#?}", names_of(&events));
    };
    assert_eq!(checkpoint_saved.occurrence.turn, Some(1));
    assert_eq!(
        checkpoint_saved.occurrence.kind,
        EventKind::CheckpointSaved {
            reference: "refs/checkpoints/1/1".to_owned(),
            commit: Some(git(
                &stage.repository(),
                &["rev-parse", "refs/checkpoints/1/1"]
            )),
        }
    );
    let [agent_message] = events_named(&events, "agent_message")[..] else {
        panic!("one message is written: {:#?}", names_of(&events));
    };
    assert_eq!(stage.body_text(agent_message), "The plan is in PLAN.md");
}

#[tokio::test]
async fn steps_of_one_agent_share_the_session_of_the_task() {
    let stage = TaskStage::with_agents(
        env!("CARGO_BIN_EXE_arteld"),
        &[(SCRIPTED_AGENT, "green-gate")],
        &format!("implement = [{SCRIPTED_AGENT:?}]\nreview = [{SCRIPTED_AGENT:?}]"),
    );
    stage.write_workflow("feature", PLAN_THEN_REVIEW_BY_ANOTHER_ROLE);
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(2, "turn_ended");

    assert_eq!(events_named(&events, "agent_started").len(), 1);
    let sessions_and_roles: Vec<(EventKind, Option<&str>)> =
        events_named(&events, "session_opened")
            .into_iter()
            .map(|event| {
                (
                    event.occurrence.kind.clone(),
                    event.occurrence.role.as_deref(),
                )
            })
            .collect();
    let the_only_session = EventKind::SessionOpened {
        session: "session-1".to_owned(),
    };
    assert_eq!(
        sessions_and_roles,
        [
            (the_only_session.clone(), Some("implement")),
            (the_only_session, Some("review")),
        ]
    );
    let prompt_of_the_second_step = stage.prompt_of_turn(SCRIPTED_AGENT, 2);
    assert_eq!(
        prompt_of_the_second_step,
        "Task: Add the cursor\n\nImplement the plan."
    );
}

#[tokio::test]
async fn session_of_another_agent_starts_with_the_summaries_and_the_changes_of_the_copy() {
    let stage = TaskStage::with_agents(
        env!("CARGO_BIN_EXE_arteld"),
        &[("builder", "green-gate"), ("reviewer", "single_turn")],
        "implement = [\"builder\"]\nreview = [\"reviewer\"]",
    );
    stage.write_workflow("feature", PLAN_THEN_REVIEW_BY_ANOTHER_ROLE);
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(2, "turn_ended");

    let agents_of_sessions: Vec<Option<&str>> = events_named(&events, "session_opened")
        .into_iter()
        .map(|event| event.occurrence.agent.as_deref())
        .collect();
    assert_eq!(agents_of_sessions, [Some("builder"), Some("reviewer")]);
    assert_eq!(stage.state_of("builder").turns_taken().unwrap(), 1);
    let first_prompt_of_the_builder = stage.prompt_of_turn("builder", 1);
    assert_eq!(
        first_prompt_of_the_builder,
        "Task: Add the cursor\n\nWrite the plan into PLAN.md."
    );
    let first_prompt_of_the_reviewer = stage.prompt_of_turn("reviewer", 1);
    let (briefing, step_brief) = first_prompt_of_the_reviewer
        .split_once("\n\nTask: Add the cursor\n\n")
        .expect("the step brief follows the briefing");
    assert_eq!(step_brief, "Implement the plan.");
    assert!(
        briefing.starts_with(
            "You continue a task that another session worked on.\n\n\
             Steps passed so far:\n\
             - `plan`: The plan is in PLAN.md\n\n\
             Changes of the working copy since the task started:\n"
        ),
        "briefing: {briefing}"
    );
    assert!(briefing.contains("+++ b/PLAN.md"), "briefing: {briefing}");
    assert!(
        briefing.contains("+1. Keep a cursor per subscriber"),
        "briefing: {briefing}"
    );
}

#[tokio::test]
async fn agent_that_returns_after_another_agent_is_not_asked_to_load_the_session_of_that_agent() {
    let stage = TaskStage::with_agents(
        env!("CARGO_BIN_EXE_arteld"),
        &[("builder", "loadable_session"), ("reviewer", "single_turn")],
        "implement = [\"builder\"]\nreview = [\"reviewer\"]",
    );
    stage.write_workflow("feature", PLAN_AND_FINISH_BY_ONE_ROLE_WITH_A_REVIEW_BETWEEN);
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with_attention(2, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(3, "turn_ended");

    let agents_and_sessions: Vec<(Option<&str>, &EventKind)> =
        events_named(&events, "session_opened")
            .into_iter()
            .map(|event| (event.occurrence.agent.as_deref(), &event.occurrence.kind))
            .collect();
    assert_eq!(
        agents_and_sessions,
        [
            (
                Some("builder"),
                &EventKind::SessionOpened {
                    session: "session-1".to_owned()
                }
            ),
            (
                Some("reviewer"),
                &EventKind::SessionOpened {
                    session: "session-1".to_owned()
                }
            ),
            (
                Some("builder"),
                &EventKind::SessionOpened {
                    session: "session-2".to_owned()
                }
            ),
        ]
    );
    assert_eq!(events_named(&events, "session_loaded"), Vec::<&_>::new());
    let prompt_of_the_returned_builder = stage.prompt_of_turn("builder", 2);
    assert!(
        prompt_of_the_returned_builder
            .starts_with("You continue a task that another session worked on.\n\n"),
        "prompt: {prompt_of_the_returned_builder}"
    );
    assert!(
        prompt_of_the_returned_builder.ends_with("\n\nTask: Add the cursor\n\nFinish the plan."),
        "prompt: {prompt_of_the_returned_builder}"
    );
}

#[tokio::test]
async fn tasks_are_numbered_per_project_and_listed_with_their_steps() {
    let stage = stage_with("green-gate");
    stage.write_workflow("feature", PLAN_THEN_IMPLEMENT);
    let mut client = client_with_the_project(&stage).await;

    let first = created_task(&mut client, "feature").await;
    stage.events_with(1, "turn_ended");
    soon(client.abandon_task(&first)).await.unwrap();
    let second = soon(client.create_task(PROJECT, "feature", "  Second task  ", None))
        .await
        .unwrap();
    stage.events_with(2, "step_entered");

    assert_eq!((second.task, second.title.as_str()), (2, "Second task"));
    let listed = soon(client.list_tasks(Some(PROJECT.to_owned())))
        .await
        .unwrap();
    assert_eq!(
        listed,
        [
            ListedTask {
                project: PROJECT.to_owned(),
                task: 1,
                title: TASK_TITLE.to_owned(),
                step: None,
                paused: false,
                skipped_after_the_pause: false,
                outcome: Some(TaskOutcome::Abandoned),
                continues: None,
            },
            ListedTask {
                project: PROJECT.to_owned(),
                task: 2,
                title: "Second task".to_owned(),
                step: Some("plan".to_owned()),
                paused: false,
                skipped_after_the_pause: false,
                outcome: None,
                continues: None,
            },
        ]
    );
    assert_eq!(soon(client.list_tasks(None)).await.unwrap(), listed);
}

#[tokio::test]
async fn requests_about_what_does_not_exist_are_refused() {
    let stage = stage_with("green-gate");
    stage.write_workflow("feature", PLAN_THEN_IMPLEMENT);
    let mut client = client_with_the_project(&stage).await;
    let missing_task = TaskAddress {
        project: PROJECT.to_owned(),
        task: 7,
    };
    let task_of_a_missing_project = TaskAddress {
        project: "ghost".to_owned(),
        task: 1,
    };

    assert_eq!(
        refusal_of(soon(client.create_task("ghost", "feature", TASK_TITLE, None)).await),
        "project `ghost` is not registered"
    );
    assert_eq!(
        refusal_of(soon(client.create_task(PROJECT, "feature", "  ", None)).await),
        "the title of a task is empty"
    );
    assert!(
        refusal_of(soon(client.create_task(PROJECT, "hotfix", TASK_TITLE, None)).await)
            .contains("hotfix")
    );
    assert_eq!(
        refusal_of(soon(client.list_tasks(Some("ghost".to_owned()))).await),
        "project `ghost` is not registered"
    );
    assert_eq!(
        refusal_of(soon(client.show_task(&missing_task)).await),
        "there is no task web/7"
    );
    assert_eq!(
        refusal_of(soon(client.signal_ready(&task_of_a_missing_project)).await),
        "project `ghost` is not registered"
    );
    assert_eq!(
        refusal_of(
            soon(client.answer_attention(
                &missing_task,
                3,
                ChosenAnswer::Option("approve".to_owned())
            ))
            .await
        ),
        "there is no task web/7"
    );
    assert_eq!(soon(client.list_tasks(None)).await.unwrap(), []);
    assert_eq!(stage.events_of_the_task(), []);
}

#[tokio::test]
async fn commands_the_task_does_not_wait_for_are_refused_and_write_nothing() {
    let stage = stage_with("green-gate");
    stage.write_workflow("feature", PLAN_THEN_IMPLEMENT);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    let events_before = stage.events_with_attention(1, "no_ready_signal");

    assert_eq!(
        refusal_of(soon(client.approve_step(&task)).await),
        "task 1 has no step under review now"
    );
    assert_eq!(
        refusal_of(soon(client.stop_task(&task)).await),
        "task 1 runs neither a turn nor a gate now"
    );
    assert_eq!(
        refusal_of(
            soon(client.answer_attention(&task, 999, ChosenAnswer::Option("approve".to_owned())))
                .await
        ),
        "task 1 has no open item 999 in the attention queue"
    );
    assert_eq!(stage.events_of_the_task(), events_before);
}
