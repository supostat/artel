mod agent_stage;

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::process::Command;
use std::time::Duration;

use agent_stage::{
    AgentStage, SCRIPTED_AGENT, Told, acp_agent, drafts_told_in, ended, keeper, message,
    pid_of_the_agent_kept_by, pid_of_the_keeper, rest_of_the_turn, task_of_the_stage,
};
use artel_agents::{AcpSession, AgentProcess, PushGuard, SessionEvent};
use artel_core::environment::VARIABLES_PASSED_ALWAYS;
use artel_proto::{EventKind, VARIABLE_WITH_THE_NAME_OF_THE_AGENT};
use jiff::Timestamp;
use rustix::io::Errno;
use rustix::process::{Pid, test_kill_process};

const VARIABLES_SET_BY_THE_SHELL: [&str; 4] = ["PWD", "OLDPWD", "SHLVL", "_"];

fn tool_call(
    turn: u64,
    call: &str,
    title: &str,
    kind: &str,
    status: &str,
) -> (Option<u64>, EventKind) {
    (
        Some(turn),
        EventKind::ToolCall {
            call: call.to_owned(),
            title: Some(title.to_owned()),
            kind: Some(kind.to_owned()),
            status: Some(status.to_owned()),
        },
    )
}

#[tokio::test]
async fn a_turn_is_written_to_the_journal_as_events_that_carry_its_number() {
    let stage = AgentStage::new();
    let mut journal = stage.journal();
    let already_written = journal.read_after(0).unwrap().len();
    let mut session = stage
        .open(&stage.agent_playing("mixed_turn"), stage.setup())
        .await;

    session.prompt(3, "Describe the notes").unwrap();
    let turn = rest_of_the_turn(&mut session).await;
    for event in &turn {
        if let SessionEvent::Draft(draft) = event {
            let body = draft.body.as_deref().unwrap();
            journal
                .append_with_body(draft.occurrence.clone(), body.as_bytes())
                .unwrap();
        }
    }

    let written = &journal.read_after(0).unwrap()[already_written..];
    let written_kinds: Vec<(Option<u64>, EventKind)> = written
        .iter()
        .map(|event| (event.occurrence.turn, event.occurrence.kind.clone()))
        .collect();
    let written_messages: Vec<String> = written
        .iter()
        .filter(|event| event.occurrence.kind == EventKind::AgentMessage)
        .map(|event| {
            String::from_utf8(journal.read_body(event.body.as_ref().unwrap()).unwrap()).unwrap()
        })
        .collect();
    assert_eq!(
        written_kinds,
        vec![
            (Some(3), EventKind::AgentMessage),
            tool_call(3, "read-1", "Read notes.txt", "read", "completed"),
            tool_call(3, "write-1-4", "Write notes.txt", "edit", "completed"),
            (Some(3), EventKind::AgentMessage),
        ]
    );
    assert_eq!(written_messages, vec!["Looking at the notes", "Done"]);
    assert_eq!(turn.last(), Some(&ended(3, "end_turn")));
    assert_eq!(
        stage.state_of(SCRIPTED_AGENT).prompt_of(1).unwrap(),
        "Describe the notes"
    );
}

#[tokio::test]
async fn the_next_turn_carries_its_own_number() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(&stage.agent_playing("mixed_turn"), stage.setup())
        .await;
    session.prompt(3, "Describe the notes").unwrap();
    rest_of_the_turn(&mut session).await;

    session.prompt(5, "Go on").unwrap();
    let second_turn = rest_of_the_turn(&mut session).await;

    assert_eq!(
        drafts_told_in(&second_turn),
        vec![message(5, "Second turn")]
    );
    assert_eq!(second_turn.last(), Some(&ended(5, "end_turn")));
}

#[tokio::test]
async fn an_opened_session_reports_the_process_and_the_capabilities_of_the_agent() {
    let stage = AgentStage::new();
    let before_the_start = Timestamp::now();

    let session = stage
        .open(&stage.agent_playing("mixed_turn"), stage.setup())
        .await;

    let reported: Vec<Told> = session
        .opening_drafts()
        .iter()
        .map(|draft| {
            (
                draft.occurrence.turn,
                draft.occurrence.kind.clone(),
                draft.body.clone(),
            )
        })
        .collect();
    let [
        (None, EventKind::AgentStarted { pid, started_at }, None),
        (None, capabilities, None),
    ] = reported.as_slice()
    else {
        panic!("unexpected opening drafts: {reported:?}");
    };
    let program_of_the_agent = Command::new("ps")
        .args([
            "-p",
            &pid_of_the_agent_kept_by(*pid).to_string(),
            "-o",
            "command=",
        ])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&program_of_the_agent.stdout).contains("artel-fake-agent"),
        "pid {pid} does not keep the agent"
    );
    assert!(
        before_the_start.as_second() - 2 <= started_at.as_second()
            && started_at.as_second() <= Timestamp::now().as_second(),
        "start time {started_at} is not the time of this start"
    );
    assert_eq!(
        capabilities,
        &EventKind::AgentCapabilities {
            load_session: false,
            mcp_http: false,
            mcp_sse: false,
            modes: Vec::new(),
        }
    );
    assert_eq!(session.id(), "session-1");
    assert!(!session.was_loaded());
}

fn processes_of_the_group(leader: u32) -> Vec<String> {
    let listing = Command::new("pgrep")
        .args(["-g", &leader.to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&listing.stdout)
        .lines()
        .map(str::to_owned)
        .collect()
}

#[tokio::test]
async fn the_group_of_the_agent_is_led_by_its_keeper_and_ends_with_the_session() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(&stage.agent_playing("long_command"), stage.setup())
        .await;
    let pid = pid_of_the_keeper(&session);
    session.prompt(1, "Run the long command").unwrap();
    while processes_of_the_group(pid).len() < 3 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let group_during_the_turn = processes_of_the_group(pid);

    drop(session);
    let mut group_after_the_session = processes_of_the_group(pid);
    for _ in 0..250 {
        if group_after_the_session.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        group_after_the_session = processes_of_the_group(pid);
    }

    assert!(group_during_the_turn.contains(&pid.to_string()));
    assert_eq!(group_after_the_session, Vec::<String>::new());
}

#[tokio::test]
async fn the_keeper_does_not_stay_unreaped_once_its_session_is_dropped() {
    let stage = AgentStage::new();
    let session = stage
        .open(&stage.agent_playing("three_turns"), stage.setup())
        .await;
    let keeper = Pid::from_raw(i32::try_from(pid_of_the_keeper(&session)).unwrap()).unwrap();
    assert_eq!(test_kill_process(keeper), Ok(()));

    drop(session);

    assert_eq!(test_kill_process(keeper), Err(Errno::SRCH));
}

fn variables_of_the_test_itself<'names>(
    names: impl IntoIterator<Item = &'names str>,
) -> BTreeMap<String, String> {
    names
        .into_iter()
        .filter_map(|name| Some((name.to_owned(), env::var(name).ok()?)))
        .collect()
}

#[tokio::test]
async fn the_agent_gets_the_listed_variables_and_the_push_guard_and_nothing_else() {
    let named_by_the_agent = "CARGO_PKG_NAME";
    let named_by_the_project = "CARGO_PKG_VERSION";
    for name in [
        named_by_the_agent,
        named_by_the_project,
        "CARGO_MANIFEST_DIR",
    ] {
        assert!(env::var_os(name).is_some(), "the test runs without {name}");
    }
    let stage = AgentStage::new();
    let settings = stage.settings(
        &stage
            .description_of(SCRIPTED_AGENT, "environment")
            .replace("\"PATH\"", &format!("{named_by_the_agent:?}")),
    );
    let process = AgentProcess::start(
        &keeper(),
        &stage.launched_processes,
        &task_of_the_stage(),
        &acp_agent(&settings, SCRIPTED_AGENT),
        &[named_by_the_project.to_owned()],
        &stage.copy(),
        &PushGuard::of_repository(&stage.copy()).unwrap(),
    )
    .await
    .unwrap();
    let mut session = AcpSession::open(process, stage.setup()).await.unwrap();

    session.prompt(1, "Show the environment").unwrap();
    rest_of_the_turn(&mut session).await;

    let printed = fs::read_to_string(stage.copy().join("environment.txt")).unwrap();
    let (push_guard, listed): (BTreeMap<String, String>, BTreeMap<String, String>) = printed
        .lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(name, _)| !VARIABLES_SET_BY_THE_SHELL.contains(name))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .partition(|(name, _)| name.starts_with("GIT_CONFIG_"));
    let mut expected = variables_of_the_test_itself(
        VARIABLES_PASSED_ALWAYS
            .into_iter()
            .chain([named_by_the_agent, named_by_the_project]),
    );
    expected.insert(
        VARIABLE_WITH_THE_NAME_OF_THE_AGENT.to_owned(),
        SCRIPTED_AGENT.to_owned(),
    );
    assert_eq!(listed, expected);
    assert!(push_guard.contains_key("GIT_CONFIG_COUNT"));
}

#[tokio::test]
async fn a_turn_whose_agent_exits_fails_and_the_session_closes() {
    let stage = AgentStage::new();
    let mut session = stage
        .open(&stage.agent_playing("exit"), stage.setup())
        .await;

    session.prompt(4, "Leave").unwrap();
    let turn = rest_of_the_turn(&mut session).await;
    let after_the_turn = agent_stage::next_event(&mut session).await;

    assert_eq!(drafts_told_in(&turn), vec![message(4, "Before the exit")]);
    let reason = "the agent closed the connection".to_owned();
    assert_eq!(
        turn.last(),
        Some(&SessionEvent::TurnFailed {
            turn: 4,
            failure: reason.clone(),
            provider_failure: None,
        })
    );
    assert_eq!(after_the_turn, SessionEvent::Closed { reason });
}
