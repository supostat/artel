mod agent_stage;

use std::path::{Path, PathBuf};
use std::time::Duration;

use agent_stage::{AgentStage, drafts_told_in, ended, message, next_draft, rest_of_the_turn};
use artel_agents::harness_tools::{HarnessToolCall, HarnessToolsSetup, ToolAnswer, ToolRequest};
use artel_agents::{AcpSession, SessionEvent, SessionSetup, ToolServer};
use artel_core::attention::AgentQuestion;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

const LONGEST_WAIT_FOR_AN_ANSWER: Duration = Duration::from_secs(60);
const REFUSAL_OUTSIDE_A_TURN: &str = "no turn of the step is running: the harness takes a call of \
                                      its tools only during a turn";

fn request_of(tool: &str, arguments: Value) -> ToolRequest {
    let Value::Object(arguments) = arguments else {
        panic!("{arguments} is not an object");
    };
    ToolRequest {
        tool: tool.to_owned(),
        arguments,
    }
}

fn directory_of_the_socket() -> TempDir {
    tempfile::Builder::new()
        .prefix("artel-")
        .tempdir_in("/tmp")
        .unwrap()
}

fn setup_with_tools(stage: &AgentStage, socket: PathBuf) -> SessionSetup {
    SessionSetup {
        harness_tools: Some(HarnessToolsSetup {
            socket,
            bridge: ToolServer {
                name: "artel".to_owned(),
                program: PathBuf::from("/usr/bin/false"),
                arguments: Vec::new(),
            },
        }),
        ..stage.setup()
    }
}

struct BridgeSide {
    lines: BufReader<UnixStream>,
}

impl BridgeSide {
    async fn connected_to(socket: &Path) -> Self {
        Self {
            lines: BufReader::new(UnixStream::connect(socket).await.unwrap()),
        }
    }

    async fn answer_to(&mut self, request: &ToolRequest) -> ToolAnswer {
        let mut line = serde_json::to_string(request).unwrap();
        line.push('\n');
        self.lines
            .get_mut()
            .write_all(line.as_bytes())
            .await
            .unwrap();
        let mut answer = String::new();
        self.lines.read_line(&mut answer).await.unwrap();
        serde_json::from_str(&answer).unwrap()
    }
}

async fn answer_while_the_session_listens(
    session: &mut AcpSession,
    bridge: &mut BridgeSide,
    request: &ToolRequest,
) -> (ToolAnswer, Vec<SessionEvent>) {
    let mut events_meanwhile = Vec::new();
    let answer = tokio::time::timeout(LONGEST_WAIT_FOR_AN_ANSWER, async {
        tokio::select! {
            answer = bridge.answer_to(request) => answer,
            () = async {
                loop {
                    events_meanwhile.push(session.next_event().await);
                }
            } => unreachable!("the loop of events does not end"),
        }
    })
    .await
    .expect("the session did not answer the call in time");
    (answer, events_meanwhile)
}

#[test]
fn call_with_the_arguments_of_its_tool_is_read() {
    assert_eq!(
        HarnessToolCall::read(&request_of("step_done", json!({ "summary": "Done." }))),
        Ok(HarnessToolCall::StepDone {
            summary: "Done.".to_owned()
        })
    );
    assert_eq!(
        HarnessToolCall::read(&request_of("blocked", json!({ "reason": "No access." }))),
        Ok(HarnessToolCall::Blocked {
            reason: "No access.".to_owned()
        })
    );
    assert_eq!(
        HarnessToolCall::read(&request_of(
            "ask",
            json!({
                "question": "Where does the cursor live?",
                "options": ["In the header", "In the body"],
                "recommended": "In the body",
                "rationale": "The body is versioned.",
                "confidence": 1,
            })
        )),
        Ok(HarnessToolCall::Ask {
            question: AgentQuestion {
                question: "Where does the cursor live?".to_owned(),
                options: vec!["In the header".to_owned(), "In the body".to_owned()],
                recommended: Some("In the body".to_owned()),
                rationale: Some("The body is versioned.".to_owned()),
            },
            confidence: Some(1.0),
        })
    );
    assert_eq!(
        HarnessToolCall::read(&request_of("ask", json!({ "question": "Go on?" }))),
        Ok(HarnessToolCall::Ask {
            question: AgentQuestion {
                question: "Go on?".to_owned(),
                options: Vec::new(),
                recommended: None,
                rationale: None,
            },
            confidence: None,
        })
    );
}

#[test]
fn call_that_breaks_the_rules_of_its_tool_is_refused_naming_the_argument() {
    for (tool, arguments, refusal) in [
        (
            "task.signal_ready",
            json!({}),
            "the harness offers no tool `task.signal_ready`: its tools are `step_done`, `ask` \
             and `blocked`",
        ),
        (
            "step_done",
            json!({}),
            "`step_done`: missing field `summary`",
        ),
        (
            "step_done",
            json!({ "summary": " \n" }),
            "`step_done`: `summary` is empty",
        ),
        (
            "step_done",
            json!({ "summary": "Done.", "skip_gate": true }),
            "`step_done`: unknown field `skip_gate`, expected `summary`",
        ),
        (
            "blocked",
            json!({ "reason": "" }),
            "`blocked`: `reason` is empty",
        ),
        (
            "ask",
            json!({ "question": "" }),
            "`ask`: `question` is empty",
        ),
        (
            "ask",
            json!({ "question": "Where?", "options": ["Here", " "] }),
            "`ask`: `options` is empty",
        ),
        (
            "ask",
            json!({ "question": "Where?", "options": ["Here", "There"], "recommended": "here" }),
            "`ask`: `recommended` has to repeat one of `options` word for word, `here` is not \
             among them",
        ),
        (
            "ask",
            json!({ "question": "Where?", "recommended": "Here" }),
            "`ask`: `recommended` has to repeat one of `options` word for word, `Here` is not \
             among them",
        ),
        (
            "ask",
            json!({ "question": "Where?", "confidence": 1.5 }),
            "`ask`: `confidence` is a number from 0 to 1, not 1.5",
        ),
        (
            "ask",
            json!({ "question": "Where?", "confidence": -0.1 }),
            "`ask`: `confidence` is a number from 0 to 1, not -0.1",
        ),
    ] {
        assert_eq!(
            HarnessToolCall::read(&request_of(tool, arguments.clone())),
            Err(refusal.to_owned()),
            "{tool} {arguments}"
        );
    }
}

#[tokio::test]
async fn call_outside_a_turn_is_refused_and_the_connected_bridge_is_told_once() {
    let stage = AgentStage::new();
    let directory = directory_of_the_socket();
    let socket = directory.path().join("tools.sock");
    let mut session = stage
        .open(
            &stage.agent_playing("cancelled_turn"),
            setup_with_tools(&stage, socket.clone()),
        )
        .await;
    let mut bridge = BridgeSide::connected_to(&socket).await;
    let step_done = request_of("step_done", json!({ "summary": "Done." }));

    let (first_answer, events_of_the_first_call) =
        answer_while_the_session_listens(&mut session, &mut bridge, &step_done).await;
    let (second_answer, events_of_the_second_call) =
        answer_while_the_session_listens(&mut session, &mut bridge, &step_done).await;

    assert_eq!(first_answer, ToolAnswer::refused(REFUSAL_OUTSIDE_A_TURN));
    assert_eq!(second_answer, ToolAnswer::refused(REFUSAL_OUTSIDE_A_TURN));
    assert_eq!(events_of_the_first_call, [SessionEvent::ToolsConnected]);
    assert_eq!(events_of_the_second_call, []);
}

#[tokio::test]
async fn call_during_a_turn_is_taken_with_the_number_of_the_turn_until_a_cancel_is_asked() {
    let stage = AgentStage::new();
    let directory = directory_of_the_socket();
    let socket = directory.path().join("tools.sock");
    let mut session = stage
        .open(
            &stage.agent_playing("cancelled_turn"),
            setup_with_tools(&stage, socket.clone()),
        )
        .await;
    session.prompt(7, "Build it").unwrap();
    next_draft(&mut session).await;
    next_draft(&mut session).await;
    let mut bridge = BridgeSide::connected_to(&socket).await;
    let blocked = request_of("blocked", json!({ "reason": "No access." }));
    let malformed = request_of("blocked", json!({ "why": "No access." }));

    let (answer_during_the_turn, events_of_the_taken_call) =
        answer_while_the_session_listens(&mut session, &mut bridge, &blocked).await;
    let (answer_to_the_malformed_call, events_of_the_malformed_call) =
        answer_while_the_session_listens(&mut session, &mut bridge, &malformed).await;
    session.cancel().unwrap();
    let (answer_after_the_cancel, events_after_the_cancel) =
        answer_while_the_session_listens(&mut session, &mut bridge, &blocked).await;
    let mut rest = events_after_the_cancel;
    if rest.last() != Some(&ended(7, "cancelled")) {
        rest.extend(rest_of_the_turn(&mut session).await);
    }

    assert_eq!(
        answer_during_the_turn,
        ToolAnswer::taken("The human is told that the step is blocked. End the turn.")
    );
    assert_eq!(
        events_of_the_taken_call,
        [
            SessionEvent::ToolsConnected,
            SessionEvent::ToolCalled {
                turn: 7,
                call: HarnessToolCall::Blocked {
                    reason: "No access.".to_owned()
                },
            },
        ]
    );
    assert_eq!(
        answer_to_the_malformed_call,
        ToolAnswer::refused("`blocked`: unknown field `why`, expected `reason`")
    );
    assert_eq!(events_of_the_malformed_call, []);
    assert_eq!(
        answer_after_the_cancel,
        ToolAnswer::refused(REFUSAL_OUTSIDE_A_TURN)
    );
    assert_eq!(
        drafts_told_in(&rest),
        vec![message(7, "Sent after the cancel")]
    );
    assert_eq!(rest.last(), Some(&ended(7, "cancelled")));
}
