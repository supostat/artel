mod daemon_stage;
mod living_agent;
mod long_process;
mod task_client;
mod task_stage;

use std::fs;
use std::process::Command;

use artel_agents::start_time_of_the_system;
use artel_core::daemon_record::{KeeperNote, KeeperNotes};
use artel_proto::{Event, EventKind, OperatorClient, TaskAddress};
use jiff::{SignedDuration, Timestamp};
use living_agent::{
    AGENT_AT_WORK, NEIGHBOUR, StageWithALivingAgent, TEMPLATE, asked,
    leave_the_project_out_of_the_shared_config,
};
use long_process::LongProcess;
use rustix::process::{Pid, Signal, kill_process};
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, only_attention_item,
    question_about_the_files, soon,
};
use task_stage::{
    PROJECT, SCRIPTED_AGENT, TaskStage, events_named, names_of, pid_of_the_agent_kept_by,
    wait_until,
};

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const ANOTHER_TEMPLATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature another way."
approve = true
"#;

const AGENT_THAT_NEVER_OPENS_ITS_SESSION: &str = "echo $$ > agent.pid; exec sleep 600";

const AGENT_THAT_ENDS_RIGHT_AFTER_IT_OPENED_A_SESSION: &str = r#"
answer() {
  read -r request
  number=$(printf '%s' "$request" | sed -E 's/.*"id":("[^"]*"|[0-9]+).*/\1/')
  printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$number" "$1"
}
answer '{"protocolVersion":1,"agentCapabilities":{}}'
answer '{"sessionId":"session-1"}'
"#;

struct HungAgent {
    stage: TaskStage,
    task: TaskAddress,
    note: KeeperNote,
    agent: u32,
}

impl HungAgent {
    async fn in_the_middle_of_its_turn() -> (Self, OperatorClient) {
        let stage = stage_whose_agent_is_started_by(&format!(
            "{AGENT_THAT_ENDS_RIGHT_AFTER_IT_OPENED_A_SESSION}exec sleep 600"
        ));
        let mut client = client_with_the_project(&stage).await;
        let task = created_task(&mut client, "feature").await;
        stage.events_with(1, "turn_started");
        let note = only_note_on(&stage);
        let agent = pid_of_the_agent_kept_by(note.pid);
        let hung_agent = Self {
            stage,
            task,
            note,
            agent,
        };
        (hung_agent, client)
    }

    fn outlives_the_killed_daemon_and_its_killed_keeper(&mut self) -> bool {
        self.stage.kill_daemon();
        kill_the_keeper(&self.note);
        wait_until("the end of the keeper", || has_ended(self.note.pid));
        !has_ended(self.agent)
    }
}

fn stage_whose_agent_is_started_by(script: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "single_turn");
    stage.start_the_agent_by_shell(script);
    stage.write_workflow("feature", ONE_STEP);
    stage
}

fn keeper_notes_of(stage: &TaskStage) -> KeeperNotes {
    stage.stage.daemon_record().keeper_notes()
}

fn only_note_on(stage: &TaskStage) -> KeeperNote {
    let notes = keeper_notes_of(stage).read().unwrap();
    let [note] = &notes[..] else {
        panic!("one keeper is noted: {notes:#?}");
    };
    note.clone()
}

fn wait_until_no_keeper_is_noted_on(stage: &TaskStage) {
    let notes = keeper_notes_of(stage);
    wait_until("the end of the notes of the keepers", || {
        notes.read().unwrap().is_empty()
    });
}

fn note_of_a_keeper_that_ran_as(pid: u32, started_at: Timestamp) -> KeeperNote {
    KeeperNote {
        pid,
        started_at,
        task: TaskAddress {
            project: PROJECT.to_owned(),
            task: 1,
        },
        agent: SCRIPTED_AGENT.to_owned(),
    }
}

fn kill_the_keeper(note: &KeeperNote) {
    let keeper = Pid::from_raw(i32::try_from(note.pid).unwrap()).unwrap();
    kill_process(keeper, Signal::KILL).unwrap();
}

fn has_ended(pid: u32) -> bool {
    let state = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap()
        .stdout;
    state.is_empty() || state.starts_with(b"Z")
}

fn assert_one_loss_is_told_in(events: &[Event], note: &KeeperNote) {
    let [lost] = events_named(events, "agent_keeper_lost")[..] else {
        panic!("one keeper is lost: {:#?}", names_of(events));
    };
    assert_eq!(
        lost.occurrence.kind,
        EventKind::AgentKeeperLost {
            pid: note.pid,
            started_at: note.started_at,
            kept_task: note.task.clone(),
        }
    );
    assert_eq!(lost.occurrence.agent.as_deref(), Some(SCRIPTED_AGENT));
}

fn assert_no_loss_is_told_in(events: &[Event]) {
    assert_eq!(
        events_named(events, "agent_keeper_lost"),
        Vec::<&Event>::new()
    );
}

#[tokio::test]
async fn agent_that_ended_by_itself_leaves_no_note_and_no_loss() {
    let stage = stage_whose_agent_is_started_by(AGENT_THAT_ENDS_RIGHT_AFTER_IT_OPENED_A_SESSION);
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    stage.events_with(1, "attention_raised");

    wait_until_no_keeper_is_noted_on(&stage);
    assert_no_loss_is_told_in(&stage.events());
}

#[tokio::test]
async fn closed_task_leaves_no_note_and_no_loss() {
    let (living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let note = only_note_on(&living.stage);

    soon(client.abandon_task(&living.task)).await.unwrap();

    wait_until_no_keeper_is_noted_on(&living.stage);
    assert_eq!(note.task, living.task);
    assert_eq!(note.agent, SCRIPTED_AGENT);
    assert!(has_ended(note.pid));
    assert_no_loss_is_told_in(&living.stage.events());
}

#[tokio::test]
async fn stopped_daemon_leaves_no_note_and_no_loss() {
    let (mut living, _client) = StageWithALivingAgent::between_its_turns().await;
    let note = only_note_on(&living.stage);

    living.stage.stop_daemon();

    assert_eq!(keeper_notes_of(&living.stage).read().unwrap(), []);
    assert!(has_ended(note.pid));
    assert_no_loss_is_told_in(&living.stage.events());
}

#[tokio::test]
async fn agent_whose_keeper_cannot_note_itself_is_not_started() {
    let stage = stage_whose_agent_is_started_by("touch ../started; exec sleep 600");
    let mut client = client_with_the_project(&stage).await;
    fs::write(keeper_notes_of(&stage).directory(), "not a directory").unwrap();

    created_task(&mut client, "feature").await;
    let events = stage.events_with(1, "engagement_failed");

    let reason = stage.body_text(events_named(&events, "engagement_failed")[0]);
    assert!(
        reason.contains("the keeper of the agent could not note itself"),
        "{reason}"
    );
    assert!(!stage.copy_directory().join("../started").exists());
    assert_no_loss_is_told_in(&events);
}

#[tokio::test]
async fn keeper_killed_while_the_session_opens_is_told_and_its_agent_is_ended() {
    let stage = stage_whose_agent_is_started_by(AGENT_THAT_NEVER_OPENS_ITS_SESSION);
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;
    let pid_file = stage.copy_directory().join("agent.pid");
    wait_until("the start of the agent", || {
        fs::read_to_string(&pid_file).is_ok_and(|written| written.ends_with('\n'))
    });
    let agent = fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let note = only_note_on(&stage);

    kill_the_keeper(&note);
    let events = stage.events_with(1, "engagement_failed");

    assert_one_loss_is_told_in(&events, &note);
    let reason = stage.body_text(events_named(&events, "engagement_failed")[0]);
    assert!(
        reason.contains("the keeper of the agent was killed"),
        "{reason}"
    );
    wait_until("the agent to end", || has_ended(agent));
    assert!(!keeper_notes_of(&stage).hold(&note));
}

#[tokio::test]
async fn keeper_killed_in_the_middle_of_a_turn_is_told_before_the_interruption() {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "command-in-its-own-group");
    stage.write_workflow("feature", ONE_STEP);
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;
    let pid_file = stage.copy_directory().join("command.pid");
    wait_until("the command of the agent", || {
        fs::read_to_string(&pid_file).is_ok_and(|written| written.ends_with('\n'))
    });
    let command = fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let note = only_note_on(&stage);
    let agent = pid_of_the_agent_kept_by(note.pid);

    kill_the_keeper(&note);
    let events = stage.events_with(1, "turn_interrupted");

    assert_one_loss_is_told_in(&events, &note);
    let names = names_of(&events);
    let place_of = |awaited: &str| names.iter().position(|name| name == awaited);
    assert!(
        place_of("agent_keeper_lost") < place_of("turn_interrupted"),
        "{names:#?}"
    );
    assert_eq!(
        stage.body_text(events_named(&events, "turn_interrupted")[0]),
        "the keeper of the agent was killed"
    );
    wait_until("the agent and its command to end", || {
        has_ended(agent) && has_ended(command)
    });
}

#[tokio::test]
async fn keeper_killed_between_the_turns_is_told_and_the_question_to_the_human_stays() {
    let (living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let note = only_note_on(&living.stage);
    let agent = pid_of_the_agent_kept_by(note.pid);
    let question = only_attention_item(&mut client).await;

    kill_the_keeper(&note);
    let events = living.stage.events_with(1, "agent_keeper_lost");

    assert_one_loss_is_told_in(&events, &note);
    assert_eq!(events_named(&events, "turn_interrupted"), Vec::<&_>::new());
    wait_until("the agent to end", || has_ended(agent));
    wait_until_no_keeper_is_noted_on(&living.stage);
    assert_eq!(only_attention_item(&mut client).await, question);
}

#[tokio::test]
async fn living_keeper_of_a_killed_daemon_is_ended_at_the_next_start_and_is_not_lost() {
    let (mut hung, _client) = HungAgent::in_the_middle_of_its_turn().await;

    hung.stage.kill_daemon();
    let both_outlived_the_daemon = !has_ended(hung.note.pid) && !has_ended(hung.agent);
    hung.stage.start_daemon_again();

    assert!(both_outlived_the_daemon);
    wait_until("the keeper and the agent to end", || {
        has_ended(hung.note.pid) && has_ended(hung.agent)
    });
    assert!(!keeper_notes_of(&hung.stage).hold(&hung.note));
    assert_no_loss_is_told_in(&hung.stage.events());
}

#[tokio::test]
async fn living_keeper_beside_an_unverified_journal_is_ended_without_a_wait_for_the_answer() {
    let (mut hung, _client) = HungAgent::in_the_middle_of_its_turn().await;

    hung.stage.kill_daemon();
    fs::remove_file(hung.stage.stage.daemon_record().end_of_the_journal(PROJECT)).unwrap();
    hung.stage.start_daemon_again();

    wait_until("the keeper and the agent to end", || {
        has_ended(hung.note.pid) && has_ended(hung.agent)
    });
    let events = hung.stage.events();
    assert_eq!(events_named(&events, "unverified_journal_found").len(), 1);
    assert_eq!(
        events_named(&events, "unverified_journal_accepted"),
        Vec::<&Event>::new()
    );
    assert_no_loss_is_told_in(&events);
}

#[tokio::test]
async fn keeper_killed_with_the_daemon_is_told_at_the_next_start_and_its_agent_is_ended() {
    let (mut hung, _client) = HungAgent::in_the_middle_of_its_turn().await;

    let agent_outlived_both = hung.outlives_the_killed_daemon_and_its_killed_keeper();
    hung.stage.start_daemon_again();

    assert!(agent_outlived_both);
    let events = hung.stage.events_with(1, "agent_keeper_lost");
    assert_one_loss_is_told_in(&events, &hung.note);
    let lost = events_named(&events, "agent_keeper_lost")[0];
    assert_eq!(lost.occurrence.task, Some(hung.task.task));
    wait_until("the agent to end", || has_ended(hung.agent));
    assert!(!keeper_notes_of(&hung.stage).hold(&hung.note));
}

#[tokio::test]
async fn keeper_of_a_project_whose_removal_waits_for_an_answer_is_told_in_its_journal() {
    let (mut hung, _client) = HungAgent::in_the_middle_of_its_turn().await;

    let agent_outlived_both = hung.outlives_the_killed_daemon_and_its_killed_keeper();
    leave_the_project_out_of_the_shared_config(&hung.stage);
    hung.stage.start_daemon_again();

    assert!(agent_outlived_both);
    let events = hung.stage.events_with(1, "agent_keeper_lost");
    assert_one_loss_is_told_in(&events, &hung.note);
    let question = only_attention_item(&mut client_after_a_restart(&hung.stage).await).await;
    assert!(
        question.question.contains(AGENT_AT_WORK),
        "{}",
        question.question
    );
    wait_until("the agent to end", || has_ended(hung.agent));
}

#[tokio::test]
async fn keeper_of_a_project_that_is_gone_is_told_in_every_journal() {
    let mut living = StageWithALivingAgent::beside_a_neighbour().await;
    let notes = keeper_notes_of(&living.stage);
    living.stage.stop_daemon();
    let mut keeper = LongProcess::started_in_its_own_session();
    let note = KeeperNote {
        task: TaskAddress {
            project: "gone".to_owned(),
            task: 7,
        },
        ..note_of_a_keeper_that_ran_as(keeper.pid(), keeper.start_time())
    };
    keeper.end();
    notes.write(&note).unwrap();

    living.stage.start_daemon_again();

    for project in [PROJECT, NEIGHBOUR] {
        let events = living.stage.events_of(project);
        assert_one_loss_is_told_in(&events, &note);
        let lost = events_named(&events, "agent_keeper_lost")[0];
        assert_eq!(lost.occurrence.task, None);
    }
    assert_eq!(notes.read().unwrap(), []);
}

#[tokio::test]
async fn process_under_the_number_of_a_lost_keeper_is_left_alone() {
    let (mut living, mut client) = StageWithALivingAgent::between_its_turns().await;
    soon(client.abandon_task(&living.task)).await.unwrap();
    living.stage.stop_daemon();
    let mut process_of_someone_else = LongProcess::started_in_its_own_session();
    let note = note_of_a_keeper_that_ran_as(
        process_of_someone_else.pid(),
        process_of_someone_else.start_time() - SignedDuration::from_secs(1),
    );
    keeper_notes_of(&living.stage).write(&note).unwrap();

    living.started_again().await;

    assert!(!process_of_someone_else.has_ended());
    let events = living.stage.events_since_the_last_start_of_the_daemon();
    assert_one_loss_is_told_in(&events, &note);
}

#[tokio::test]
async fn note_from_before_the_start_of_the_system_tells_of_an_agent_at_work_and_of_no_loss() {
    let (mut living, mut client) = StageWithALivingAgent::between_its_turns().await;
    soon(client.abandon_task(&living.task)).await.unwrap();
    living.stage.stop_daemon();
    let before_the_start_of_the_system =
        start_time_of_the_system().unwrap() - SignedDuration::from_hours(1);
    let note = note_of_a_keeper_that_ran_as(4242, before_the_start_of_the_system);
    keeper_notes_of(&living.stage).write(&note).unwrap();
    living.write(TEMPLATE, ANOTHER_TEMPLATE);

    let mut client = living.started_again().await;

    let question = asked(&mut client).await;
    assert!(
        question.question.contains(AGENT_AT_WORK),
        "{}",
        question.question
    );
    assert_eq!(keeper_notes_of(&living.stage).read().unwrap(), []);
    assert_no_loss_is_told_in(&living.stage.events());
}

#[tokio::test]
async fn template_changed_after_a_stop_without_notes_brings_no_question() {
    let (mut living, mut client) = StageWithALivingAgent::between_its_turns().await;
    soon(client.abandon_task(&living.task)).await.unwrap();
    living.stage.stop_daemon();
    living.write(TEMPLATE, ANOTHER_TEMPLATE);

    let mut client = living.started_again().await;

    assert_eq!(question_about_the_files(&mut client).await, None);
}
