mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::{
    AttentionOption, AttentionReason, ChosenAnswer, CopyScript, EventKind, TaskOutcome,
};
use task_client::{client_with_the_project, created_task, only_attention_item, refusal_of, soon};
use task_stage::{SCRIPTED_AGENT, TaskStage, events_named, names_of, process_is_alive, wait_until};

const STEP_WITH_A_RED_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Make the gate pass."
gate = ["echo still red; exit 1"]
base_gate = false
"#;

const STEP_WITHOUT_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Hold the turn."
"#;

fn stage_with(scenario: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.write_project_config(&format!(
        "[worktree]\nteardown = [\"echo folded > {}\"]\n",
        stage.root().join("teardown.log").display()
    ));
    stage
}

#[tokio::test]
async fn third_red_gate_stops_the_step_and_the_answer_abandon_closes_the_task() {
    let stage = stage_with("three_turns");
    stage.write_workflow("feature", STEP_WITH_A_RED_GATE);
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    for turn in 1..=3 {
        stage.events_with_attention(turn, "no_ready_signal");
        soon(client.signal_ready(&task)).await.unwrap();
    }
    let events_at_the_ceiling = stage.events_with_attention(1, "attempt_ceiling");
    let ceiling = only_attention_item(&mut client).await;

    assert_eq!(ceiling.reason, AttentionReason::AttemptCeiling);
    assert_eq!(ceiling.step.as_deref(), Some("implement"));
    assert_eq!(
        ceiling.question,
        "The gate of step `implement` failed on attempt 3, the last one allowed. \
         Give the step more attempts or abandon the task?"
    );
    assert_eq!(
        ceiling.options,
        [
            AttentionOption {
                id: "continue".to_owned(),
                label: "Allow more attempts: 3".to_owned(),
            },
            AttentionOption {
                id: "abandon".to_owned(),
                label: "Abandon the task".to_owned(),
            },
        ]
    );
    let attempts_and_verdicts: Vec<(Option<u64>, &EventKind)> =
        events_named(&events_at_the_ceiling, "gate_finished")
            .into_iter()
            .map(|event| (event.occurrence.attempt, &event.occurrence.kind))
            .collect();
    assert_eq!(
        attempts_and_verdicts,
        [
            (Some(1), &EventKind::GateFinished { passed: false }),
            (Some(2), &EventKind::GateFinished { passed: false }),
            (Some(3), &EventKind::GateFinished { passed: false }),
        ]
    );
    assert!(!stage.root().join("teardown.log").exists());

    let abandoned = soon(client.answer_attention(
        &task,
        ceiling.number,
        ChosenAnswer::Option("abandon".to_owned()),
    ))
    .await
    .unwrap();
    let events = stage.events_with(2, "copy_script_finished");

    assert_eq!(
        abandoned.and_then(|task| task.outcome),
        Some(TaskOutcome::Abandoned)
    );
    let [task_closed] = events_named(&events, "task_closed")[..] else {
        panic!("the task closed once: {:#?}", names_of(&events));
    };
    assert!(matches!(
        task_closed.occurrence.kind,
        EventKind::TaskClosed {
            outcome: TaskOutcome::Abandoned,
            ..
        }
    ));
    let teardown = events.last().unwrap();
    assert_eq!(
        teardown.occurrence.kind,
        EventKind::CopyScriptFinished {
            script: CopyScript::Teardown,
            exit_code: Some(0),
            timed_out: false,
        }
    );
    assert_eq!(
        fs::read_to_string(stage.root().join("teardown.log")).unwrap(),
        "folded\n"
    );
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 3);
    assert_eq!(soon(client.list_attention()).await.unwrap(), []);
}

#[tokio::test]
async fn ceiling_takes_only_its_own_options() {
    let stage = stage_with("three_turns");
    stage.write_workflow("feature", STEP_WITH_A_RED_GATE);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    for turn in 1..=3 {
        stage.events_with_attention(turn, "no_ready_signal");
        soon(client.signal_ready(&task)).await.unwrap();
    }
    let events_before = stage.events_with_attention(1, "attempt_ceiling");
    let ceiling = only_attention_item(&mut client).await;

    let refusal = refusal_of(
        soon(client.answer_attention(
            &task,
            ceiling.number,
            ChosenAnswer::Option("approve".to_owned()),
        ))
        .await,
    );

    assert_eq!(
        refusal,
        format!("item {} of task 1 has no option `approve`", ceiling.number)
    );
    assert_eq!(stage.events_of_the_task(), events_before);
}

#[tokio::test]
async fn task_abandoned_in_the_middle_of_a_turn_loses_its_agent_and_folds_its_copy() {
    let stage = stage_with("hold");
    stage.write_workflow("feature", STEP_WITHOUT_A_GATE);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    let events = stage.events_with(1, "turn_started");
    wait_until("the agent to take the turn", || {
        stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap() == 1
    });
    let [agent_started] = events_named(&events, "agent_started")[..] else {
        panic!("one agent started: {:#?}", names_of(&events));
    };
    let EventKind::AgentStarted { pid: agent, .. } = agent_started.occurrence.kind else {
        panic!("not a start of an agent");
    };
    assert!(process_is_alive(agent));

    let abandoned = soon(client.abandon_task(&task)).await.unwrap();
    let events = stage.events_with(2, "copy_script_finished");

    assert_eq!(abandoned.outcome, Some(TaskOutcome::Abandoned));
    wait_until("the agent to end", || !process_is_alive(agent));
    assert_eq!(events_named(&events, "turn_ended"), Vec::<&_>::new());
    assert_eq!(
        fs::read_to_string(stage.root().join("teardown.log")).unwrap(),
        "folded\n"
    );
    assert_eq!(
        refusal_of(soon(client.signal_ready(&task)).await),
        "task 1 is closed"
    );
    assert_eq!(
        refusal_of(soon(client.abandon_task(&task)).await),
        "task 1 is closed"
    );
}
