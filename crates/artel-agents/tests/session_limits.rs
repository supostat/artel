mod agent_stage;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agent_stage::{
    AgentStage, LIMITS_NO_TURN_REACHES, SCRIPTED_AGENT, drafts_told_in, ended, message, next_event,
    pid_of_the_agent_kept_by, pid_of_the_keeper, rest_of_the_turn, task_of_the_stage,
};
use artel_agents::{AcpSession, SessionError, SessionEvent, SessionLimits, SessionSetup};
use artel_core::daemon_record::KeeperNote;
use artel_core::settings::AcpAgent;
use artel_proto::EventKind;
use rustix::process::{Pid, Signal, kill_process, test_kill_process};
use tokio::time::{Instant, timeout};

const LONGEST_END_OF_A_PROCESS: Duration = Duration::from_secs(20);
const SEVERAL_LOOKS_AT_THE_KEEPER: Duration = Duration::from_millis(1500);
const ENDS_THAT_SHOW_A_RARE_SLIP: usize = 20;

const AGENT_THAT_KILLS_ITS_KEEPER_AND_ENDS: &str = r#"
answer() {
  read -r request
  number=$(printf '%s' "$request" | sed -E 's/.*"id":("[^"]*"|[0-9]+).*/\1/')
  printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$number" "$1"
}
answer '{"protocolVersion":1,"agentCapabilities":{}}'
answer '{"sessionId":"session-1"}'
read -r prompt
kill -9 $PPID
"#;

fn setup_with(stage: &AgentStage, limits: SessionLimits) -> SessionSetup {
    SessionSetup {
        limits,
        ..stage.setup()
    }
}

fn file_of_the_pid(stage: &AgentStage) -> PathBuf {
    stage.root().join("background.pid")
}

fn agent_with_a_background_process(stage: &AgentStage, scenario: &str) -> AcpAgent {
    stage.agent_started_by_shell(&format!(
        "sleep 600 & echo $! > '{}'; exec {}",
        file_of_the_pid(stage).display(),
        stage.shell_command_playing(scenario)
    ))
}

fn process_named_in(file: &Path) -> Pid {
    process_with(fs::read_to_string(file).unwrap().trim().parse().unwrap())
}

fn process_with(pid: u32) -> Pid {
    Pid::from_raw(i32::try_from(pid).unwrap()).unwrap()
}

fn pids_of(notes: &[KeeperNote]) -> Vec<u32> {
    notes.iter().map(|note| note.pid).collect()
}

async fn ends_in_time(process: Pid) -> bool {
    timeout(LONGEST_END_OF_A_PROCESS, async {
        while test_kill_process(process).is_ok() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .is_ok()
}

#[tokio::test]
async fn turn_over_its_limit_is_told_and_cancelled() {
    let stage = AgentStage::new();
    let limits = SessionLimits {
        turn: Duration::from_millis(500),
        ..LIMITS_NO_TURN_REACHES
    };
    let mut session = stage
        .open(&stage.agent_playing("hold"), setup_with(&stage, limits))
        .await;
    session.prompt(1, "Hold on").unwrap();

    let told_before_the_limit = next_event(&mut session).await;
    let limit = next_event(&mut session).await;
    let end = next_event(&mut session).await;

    assert_eq!(
        drafts_told_in(&[told_before_the_limit]),
        [message(1, "Holding")]
    );
    assert_eq!(limit, SessionEvent::TurnTimedOut { turn: 1 });
    assert_eq!(end, ended(1, "cancelled"));
}

#[tokio::test]
async fn agent_that_leaves_the_cancel_unanswered_is_stopped_with_its_processes() {
    let stage = AgentStage::new();
    let limits = SessionLimits {
        turn: Duration::from_millis(500),
        answer_to_cancel: Duration::from_millis(300),
        ..LIMITS_NO_TURN_REACHES
    };
    let mut session = stage
        .open(
            &agent_with_a_background_process(&stage, "hang"),
            setup_with(&stage, limits),
        )
        .await;
    session.prompt(1, "Work").unwrap();

    let told_before_the_limit = next_event(&mut session).await;
    let limit = next_event(&mut session).await;
    let failed_turn = next_event(&mut session).await;
    let closing = next_event(&mut session).await;

    let reason = "the agent did not answer the cancel within 300ms and was stopped".to_owned();
    assert_eq!(
        drafts_told_in(&[told_before_the_limit]),
        [message(1, "Hanging")]
    );
    assert_eq!(limit, SessionEvent::TurnTimedOut { turn: 1 });
    assert_eq!(
        failed_turn,
        SessionEvent::TurnFailed {
            turn: 1,
            failure: reason.clone(),
            provider_failure: None,
        }
    );
    assert_eq!(closing, SessionEvent::Closed { reason });
    assert!(ends_in_time(process_named_in(&file_of_the_pid(&stage))).await);
}

#[tokio::test]
async fn cancel_of_the_human_has_the_same_limit_and_tells_no_timeout() {
    let stage = AgentStage::new();
    let limits = SessionLimits {
        answer_to_cancel: Duration::from_millis(300),
        ..LIMITS_NO_TURN_REACHES
    };
    let mut session = stage
        .open(&stage.agent_playing("hang"), setup_with(&stage, limits))
        .await;
    session.prompt(1, "Work").unwrap();

    session.cancel().unwrap();
    let turn = rest_of_the_turn(&mut session).await;
    let closing = next_event(&mut session).await;

    assert!(
        matches!(turn.last(), Some(SessionEvent::TurnFailed { turn: 1, .. })),
        "unexpected end of the turn: {turn:?}"
    );
    assert!(
        matches!(closing, SessionEvent::Closed { .. }),
        "unexpected event after the turn: {closing:?}"
    );
}

#[tokio::test]
async fn both_counts_stand_while_the_human_decides_and_the_turn_goes_on_from_the_same_place() {
    let stage = AgentStage::new();
    let limits = SessionLimits {
        turn: Duration::from_secs(3),
        silence: Duration::from_millis(200),
        ..LIMITS_NO_TURN_REACHES
    };
    let mut session = stage
        .open(
            &stage.agent_playing("hold-after-permission"),
            setup_with(&stage, limits),
        )
        .await;
    session.prompt(1, "Edit the notes").unwrap();

    let asked = next_event(&mut session).await;
    let while_the_human_decides = timeout(Duration::from_secs(4), session.next_event()).await;
    session.decide_permission("edit-1", "allow").unwrap();
    let answered_at = Instant::now();
    let answer = next_event(&mut session).await;
    let limit = next_event(&mut session).await;
    let time_after_the_answer = answered_at.elapsed();

    assert!(
        matches!(asked, SessionEvent::PermissionRequested { turn: 1, .. }),
        "unexpected event before the answer: {asked:?}"
    );
    assert!(
        while_the_human_decides.is_err(),
        "a count went on: {while_the_human_decides:?}"
    );
    assert_eq!(
        drafts_told_in(&[answer]),
        [message(1, "permission edit-1: allow")]
    );
    assert_eq!(limit, SessionEvent::TurnTimedOut { turn: 1 });
    assert!(
        time_after_the_answer < limits.turn,
        "the count of the turn began anew: {time_after_the_answer:?}"
    );
}

#[tokio::test]
async fn killed_keeper_closes_the_session_without_a_wait_for_the_silence_of_its_agent() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(
            &agent_with_a_background_process(&stage, "hang"),
            stage.setup(),
        )
        .await;
    let keeper = pid_of_the_keeper(&session);
    let agent = process_with(pid_of_the_agent_kept_by(keeper));
    let notes = stage.keeper_notes().read().unwrap();
    session.prompt(1, "Work").unwrap();
    kill_process(process_with(keeper), Signal::KILL).unwrap();
    let turn = rest_of_the_turn(&mut session).await;
    let lost_keepers_at_the_end_of_the_turn = stage.lost_keepers();
    let closing = next_event(&mut session).await;

    let reason = "the keeper of the agent was killed".to_owned();
    assert_eq!(drafts_told_in(&turn), [message(1, "Hanging")]);
    assert_eq!(
        turn.last(),
        Some(&SessionEvent::TurnFailed {
            turn: 1,
            failure: reason.clone(),
            provider_failure: None,
        })
    );
    assert_eq!(closing, SessionEvent::Closed { reason });
    assert_eq!(pids_of(&notes), [keeper]);
    assert_eq!(lost_keepers_at_the_end_of_the_turn, notes);
    assert_eq!(stage.keeper_notes().read().unwrap(), notes);
    assert!(ends_in_time(agent).await);
    assert!(ends_in_time(process_named_in(&file_of_the_pid(&stage))).await);
    drop(session);
    assert_eq!(stage.lost_keepers(), notes);
}

#[tokio::test]
async fn keeper_killed_between_the_turns_closes_the_session() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(&stage.agent_playing("hang"), stage.setup())
        .await;
    let keeper = pid_of_the_keeper(&session);
    let agent = process_with(pid_of_the_agent_kept_by(keeper));

    kill_process(process_with(keeper), Signal::KILL).unwrap();
    let closing = next_event(&mut session).await;

    let reason = "the keeper of the agent was killed".to_owned();
    assert_eq!(closing, SessionEvent::Closed { reason });
    assert_eq!(pids_of(&stage.lost_keepers()), [keeper]);
    assert!(ends_in_time(agent).await);
}

#[tokio::test]
async fn keeper_killed_while_the_session_opens_ends_the_opening() {
    let stage = AgentStage::new();
    let agent = stage.agent_started_by_shell(&format!(
        "echo $$ > '{}'; exec sleep 600",
        file_of_the_pid(&stage).display()
    ));
    let process = stage.start(&agent).await.unwrap();
    let file_of_the_pid = file_of_the_pid(&stage);
    while !fs::read_to_string(&file_of_the_pid).is_ok_and(|written| written.ends_with('\n')) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let notes = stage.keeper_notes().read().unwrap();
    let [keeper] = pids_of(&notes)[..] else {
        panic!("one keeper is noted: {notes:#?}");
    };

    kill_process(process_with(keeper), Signal::KILL).unwrap();
    let opening = timeout(
        LONGEST_END_OF_A_PROCESS,
        AcpSession::open(process, stage.setup()),
    )
    .await
    .expect("the opening ends without its limit");

    let Err(refusal) = opening else {
        panic!("a session opened without a keeper");
    };
    assert_eq!(refusal.to_string(), "the keeper of the agent was killed");
    assert_eq!(stage.lost_keepers(), notes);
    assert!(ends_in_time(process_named_in(&file_of_the_pid)).await);
}

#[tokio::test]
async fn keeper_whose_note_was_removed_before_it_was_killed_is_lost_all_the_same() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(&stage.agent_playing("hang"), stage.setup())
        .await;
    let keeper = pid_of_the_keeper(&session);
    let notes = stage.keeper_notes().read().unwrap();
    for note in &notes {
        stage.keeper_notes().remove(note).unwrap();
    }

    kill_process(process_with(keeper), Signal::KILL).unwrap();
    next_event(&mut session).await;

    assert_eq!(pids_of(&notes), [keeper]);
    assert_eq!(stage.lost_keepers(), notes);
}

#[tokio::test]
async fn keeper_that_ended_by_itself_but_is_still_noted_is_lost() {
    let stage = AgentStage::new();
    let process = stage
        .start_kept_by(
            &stage.keeper_that_leaves_its_agent(),
            &stage.agent_playing("hang"),
        )
        .await
        .unwrap();
    let mut session = AcpSession::open(process, stage.setup()).await.unwrap();
    let EventKind::AgentStarted { pid, started_at } = session.opening_drafts()[0].occurrence.kind
    else {
        panic!("the session does not report the start of its agent");
    };
    let note = KeeperNote {
        pid,
        started_at,
        task: task_of_the_stage(),
        agent: SCRIPTED_AGENT.to_owned(),
    };

    stage.keeper_notes().write(&note).unwrap();
    let closing = next_event(&mut session).await;

    let reason = "the keeper of the agent was killed".to_owned();
    assert_eq!(closing, SessionEvent::Closed { reason });
    assert_eq!(stage.lost_keepers(), [note]);
}

#[tokio::test]
async fn suspended_keeper_is_not_lost() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(&stage.agent_playing("hang"), stage.setup())
        .await;
    let keeper = process_with(pid_of_the_keeper(&session));

    kill_process(keeper, Signal::STOP).unwrap();
    let event = timeout(SEVERAL_LOOKS_AT_THE_KEEPER, session.next_event()).await;
    drop(session);

    assert!(event.is_err(), "{event:?}");
    assert_eq!(stage.lost_keepers(), []);
    assert_eq!(stage.keeper_notes().read().unwrap(), []);
}

#[tokio::test]
async fn keeper_killed_by_its_agent_right_before_the_agent_ends_is_lost() {
    for _ in 0..ENDS_THAT_SHOW_A_RARE_SLIP {
        let stage = AgentStage::new();
        let mut session = stage
            .open(
                &stage.agent_started_by_shell(AGENT_THAT_KILLS_ITS_KEEPER_AND_ENDS),
                stage.setup(),
            )
            .await;
        let keeper = pid_of_the_keeper(&session);

        session.prompt(1, "Work").unwrap();
        rest_of_the_turn(&mut session).await;

        assert_eq!(pids_of(&stage.lost_keepers()), [keeper]);
    }
}

#[tokio::test]
async fn keeper_that_ended_by_itself_and_left_its_agent_is_found_out_by_the_silence() {
    let stage = AgentStage::new();
    let limits = SessionLimits {
        silence: Duration::from_secs(2),
        ..LIMITS_NO_TURN_REACHES
    };
    let keeper = stage.keeper_that_leaves_its_agent();
    let process = stage
        .start_kept_by(&keeper, &stage.agent_playing("hang"))
        .await
        .unwrap();
    let mut session = AcpSession::open(process, setup_with(&stage, limits))
        .await
        .unwrap();
    session.prompt(1, "Work").unwrap();

    rest_of_the_turn(&mut session).await;
    let closing = next_event(&mut session).await;

    let reason =
        "the keeper of the agent has ended while the agent kept its connection open".to_owned();
    assert_eq!(closing, SessionEvent::Closed { reason });
    assert_eq!(stage.lost_keepers(), []);
}

#[tokio::test]
async fn silent_agent_that_is_alive_goes_on_with_its_turn() {
    let stage = AgentStage::new();
    let limits = SessionLimits {
        silence: Duration::from_millis(50),
        ..LIMITS_NO_TURN_REACHES
    };
    let mut session = stage
        .open(&stage.agent_playing("sleep"), setup_with(&stage, limits))
        .await;
    session.prompt(1, "Rest").unwrap();

    let turn = rest_of_the_turn(&mut session).await;

    assert_eq!(drafts_told_in(&turn), [message(1, "Rested")]);
    assert_eq!(turn.last(), Some(&ended(1, "end_turn")));
}

#[tokio::test]
async fn agent_that_never_opens_the_session_is_refused_with_what_it_printed_and_stopped() {
    let stage = AgentStage::new();
    let limits = SessionLimits {
        opening: Duration::from_millis(500),
        ..LIMITS_NO_TURN_REACHES
    };
    let silent_agent = stage.agent_started_by_shell(&format!(
        "echo 'please log in' >&2; echo $$ > '{}'; exec sleep 600",
        file_of_the_pid(&stage).display()
    ));

    let process = stage.start(&silent_agent).await.unwrap();
    while !fs::read_to_string(file_of_the_pid(&stage)).is_ok_and(|pid| pid.ends_with('\n')) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let outcome = AcpSession::open(process, setup_with(&stage, limits)).await;

    let Err(SessionError::NotOpened {
        stage: stage_of_the_opening,
        failure,
        printed,
    }) = outcome
    else {
        panic!("the silent agent opened a session");
    };
    assert_eq!(stage_of_the_opening, "initialize");
    assert_eq!(failure, "the session was not open within 500ms");
    assert_eq!(printed, "please log in");
    assert!(ends_in_time(process_named_in(&file_of_the_pid(&stage))).await);
}
