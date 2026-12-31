mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::{AttentionOption, AttentionReason, ChosenAnswer, EventKind, TaskOutcome};
use daemon_stage::Place;
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, only_attention_item, soon,
    task_of,
};
use task_stage::{ScriptedAgent, TaskStage, events_named, names_of};

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const FIRST_AGENT: &str = "first";
const SECOND_AGENT: &str = "second";
const MODE_NO_AGENT_OFFERS: &str = "nowhere-offered";

fn stage_with_agents_described_wrongly() -> TaskStage {
    let described_wrongly = |name| ScriptedAgent {
        name,
        scenario: "permission-modes",
        permission_mode: Some(MODE_NO_AGENT_OFFERS),
    };
    let stage = TaskStage::with_described_agents(
        env!("CARGO_BIN_EXE_arteld"),
        &[
            described_wrongly(FIRST_AGENT),
            described_wrongly(SECOND_AGENT),
        ],
        &format!("implement = [{FIRST_AGENT:?}, {SECOND_AGENT:?}]"),
    );
    stage.write_workflow("feature", ONE_STEP);
    stage
}

fn correct_the_descriptions_of_agents(stage: &TaskStage) {
    let shared_config_file = stage.stage.shared_config_file();
    let written = fs::read_to_string(&shared_config_file).unwrap();
    fs::write(
        shared_config_file,
        written.replace(MODE_NO_AGENT_OFFERS, "default"),
    )
    .unwrap();
}

fn answer(option: &str) -> ChosenAnswer {
    ChosenAnswer::Option(option.to_owned())
}

#[tokio::test]
async fn step_whose_every_agent_was_rejected_is_shown_to_the_human_with_each_reason() {
    let stage = stage_with_agents_described_wrongly();
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "no_agent_engaged");
    let no_agent = only_attention_item(&mut client).await;

    assert_eq!(
        names_of(&events)[4..],
        [
            "agent_rejected",
            "agent_rejected",
            "engagement_failed",
            "attention_raised",
        ]
    );
    assert_eq!(no_agent.reason, AttentionReason::NoAgentEngaged);
    assert_eq!(no_agent.step.as_deref(), Some("implement"));
    assert_eq!(
        no_agent.question,
        "The step has no agent to work on it: no agent of role `implement` could be engaged. \
         Try again or abandon the task?"
    );
    assert_eq!(
        no_agent.options,
        [
            AttentionOption {
                id: "retry".to_owned(),
                label: "Engage an agent again".to_owned(),
            },
            AttentionOption {
                id: "abandon".to_owned(),
                label: "Abandon the task".to_owned(),
            },
        ]
    );
    let reasons = no_agent.output.unwrap();
    let agents_and_reasons: Vec<(&str, &str)> = reasons
        .lines()
        .map(|line| line.split_once(": ").unwrap())
        .collect();
    let [(first, reason_of_the_first), (second, reason_of_the_second)] = agents_and_reasons[..]
    else {
        panic!("not one line for each agent: {reasons}");
    };
    assert_eq!((first, second), (FIRST_AGENT, SECOND_AGENT));
    assert!(reason_of_the_first.contains(MODE_NO_AGENT_OFFERS));
    assert!(reason_of_the_second.contains(MODE_NO_AGENT_OFFERS));
    let shown = soon(client.show_task(&task)).await.unwrap();
    assert_eq!((shown.stalled, shown.last_turn), (None, 0));
}

#[tokio::test]
async fn output_of_a_rejected_agent_is_kept_whole_and_its_last_lines_follow_the_reason() {
    let stage = stage_with_agents_described_wrongly();
    stage.stage.write_shared_config(
        r#"
[agents.noisy]
kind = "acp"
command = ["sh", "-c", "for number in 1 2 3 4 5 6 7; do echo line $number >&2; done"]
env = ["PATH"]

[roles]
implement = ["noisy"]
"#,
    );
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "no_agent_engaged");
    let no_agent = only_attention_item(&mut client).await;

    let [rejected] = events_named(&events, "agent_rejected")[..] else {
        panic!("one agent was rejected: {:#?}", names_of(&events));
    };
    let EventKind::AgentRejected { reason } = &rejected.occurrence.kind else {
        panic!("not a rejection of an agent");
    };
    assert!(!reason.contains("line 7"), "unexpected reason: {reason}");
    assert_eq!(
        stage.body_text(rejected),
        "line 1\nline 2\nline 3\nline 4\nline 5\nline 6\nline 7"
    );
    assert_eq!(
        no_agent.output.unwrap(),
        format!(
            "noisy: {reason}\nlast lines the agent printed:\n  line 3\n  line 4\n  line 5\n  line 6\n  line 7\n"
        )
    );
}

#[tokio::test]
async fn agent_whose_program_is_missing_is_shown_with_the_program_and_the_error_of_the_system() {
    let stage = stage_with_agents_described_wrongly();
    stage.stage.write_shared_config(
        r#"
[agents.nowhere]
kind = "acp"
command = ["agent-that-is-nowhere"]

[roles]
implement = ["nowhere"]
"#,
    );
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_agent_engaged");
    let no_agent = only_attention_item(&mut client).await;

    assert_eq!(
        no_agent.output.unwrap(),
        "nowhere: program `agent-that-is-nowhere` could not be started: \
         No such file or directory (os error 2)\n"
    );
}

#[tokio::test]
async fn answer_retry_engages_the_agent_whose_description_was_corrected() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage_with_agents_described_wrongly();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_agent_engaged");
    let no_agent = only_attention_item(&mut client).await;

    correct_the_descriptions_of_agents(&stage);
    soon(client.answer_attention(&task, no_agent.number, answer("retry")))
        .await
        .unwrap();
    let events = stage.events_with(1, "turn_ended");

    assert_eq!(events_named(&events, "engagement_failed").len(), 1);
    assert_eq!(
        events_named(&events, "session_opened")[0]
            .occurrence
            .agent
            .as_deref(),
        Some(FIRST_AGENT)
    );
    assert_eq!(stage.state_of(FIRST_AGENT).turns_taken().unwrap(), 1);
}

#[tokio::test]
async fn answer_retry_without_a_correction_asks_the_human_again() {
    let stage = stage_with_agents_described_wrongly();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_agent_engaged");
    let first_time = only_attention_item(&mut client).await;

    soon(client.answer_attention(&task, first_time.number, answer("retry")))
        .await
        .unwrap();
    stage.events_with_attention(2, "no_agent_engaged");
    let second_time = only_attention_item(&mut client).await;

    assert!(second_time.number > first_time.number);
    assert_eq!(second_time.output, first_time.output);
}

#[tokio::test]
async fn step_without_an_agent_survives_a_restart_and_can_be_abandoned() {
    let _place = Place::on_its_own();
    let mut stage = stage_with_agents_described_wrongly();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_agent_engaged");
    let before_the_restart = only_attention_item(&mut client).await;

    stage.kill_daemon();
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    let after_the_restart = only_attention_item(&mut client).await;
    let names_while_waiting = names_of(&stage.events_since_the_last_start_of_the_daemon());
    let abandoned =
        soon(client.answer_attention(&task, after_the_restart.number, answer("abandon")))
            .await
            .unwrap();

    assert_eq!(after_the_restart, before_the_restart);
    assert_eq!(names_while_waiting, ["daemon_started"]);
    assert_eq!(task_of(abandoned).outcome, Some(TaskOutcome::Abandoned));
}
