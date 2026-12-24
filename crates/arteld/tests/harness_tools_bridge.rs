mod daemon_stage;

use std::collections::BTreeSet;
use std::future::Future;
use std::path::{Path, PathBuf};

use artel_agents::harness_tools::{ToolAnswer, ToolRequest, ToolSocket, ToolSocketNews};
use daemon_stage::LONGEST_WAIT;
use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock};
use rmcp::service::RunningService;
use rmcp::transport::TokioChildProcess;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Map, Value, json};
use tempfile::TempDir;
use tokio::process::Command;

const OPERATIONS_OF_THE_OPERATOR_CHANNEL: [&str; 6] = [
    "task.signal_ready",
    "task.abandon",
    "session.send",
    "attention.answer",
    "review.approve",
    "worktree.remove",
];

struct BridgeStage {
    temporary_directory: TempDir,
}

impl BridgeStage {
    fn new() -> Self {
        Self {
            temporary_directory: tempfile::Builder::new()
                .prefix("artel-")
                .tempdir_in("/tmp")
                .unwrap(),
        }
    }

    fn socket(&self) -> PathBuf {
        self.temporary_directory.path().join("tools.sock")
    }

    async fn bridge(&self) -> RunningService<RoleClient, ()> {
        bridge_to(&self.socket()).await
    }
}

async fn bridge_to(socket: &Path) -> RunningService<RoleClient, ()> {
    let mut arteld = Command::new(env!("CARGO_BIN_EXE_arteld"));
    arteld.arg("harness-tools").arg("--socket").arg(socket);
    soon(().serve(TokioChildProcess::new(arteld).unwrap()))
        .await
        .unwrap()
}

async fn soon<Awaited>(awaited: impl Future<Output = Awaited>) -> Awaited {
    tokio::time::timeout(LONGEST_WAIT, awaited)
        .await
        .expect("the bridge did not answer in time")
}

fn call_of(tool: &'static str, arguments: Value) -> CallToolRequestParams {
    CallToolRequestParams::new(tool).with_arguments(object(arguments))
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(object) => object,
        not_an_object => panic!("{not_an_object} is not an object"),
    }
}

fn text_of(result: &CallToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(ContentBlock::as_text)
        .map(|text| text.text.as_str())
        .collect()
}

#[tokio::test]
async fn bridge_offers_exactly_the_three_tools_of_the_harness() {
    let stage = BridgeStage::new();
    let _session = ToolSocket::bind(&stage.socket()).unwrap();
    let bridge = stage.bridge().await;

    let tools = soon(bridge.list_all_tools()).await.unwrap();

    let names_and_required_arguments: Vec<(&str, &Value)> = tools
        .iter()
        .map(|tool| (tool.name.as_ref(), &tool.input_schema["required"]))
        .collect();
    assert_eq!(
        names_and_required_arguments,
        [
            ("step_done", &json!(["summary"])),
            ("ask", &json!(["question"])),
            ("blocked", &json!(["reason"])),
        ]
    );
    let arguments_of_ask: BTreeSet<&str> = tools[1].input_schema["properties"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        arguments_of_ask,
        BTreeSet::from([
            "confidence",
            "options",
            "question",
            "rationale",
            "recommended"
        ])
    );
}

#[tokio::test]
async fn bridge_passes_no_operation_of_the_operator_channel_to_the_session() {
    let stage = BridgeStage::new();
    let mut session = ToolSocket::bind(&stage.socket()).unwrap();
    let bridge = stage.bridge().await;
    let offered: Vec<String> = soon(bridge.list_all_tools())
        .await
        .unwrap()
        .into_iter()
        .map(|tool| tool.name.into_owned())
        .collect();

    let mut refusals = Vec::new();
    for operation in OPERATIONS_OF_THE_OPERATOR_CHANNEL {
        let answer =
            soon(bridge.call_tool(call_of(operation, json!({ "project": "web", "task": 1 }))))
                .await
                .unwrap();
        refusals.push((answer.is_error, text_of(&answer)));
    }
    let (_answer_to_blocked, calls_that_reached_the_session) = soon(async {
        tokio::join!(
            bridge.call_tool(call_of("blocked", json!({ "reason": "No access." }))),
            async {
                let ToolSocketNews::BridgeConnected = session.next().await else {
                    panic!("the bridge connects before it calls");
                };
                let ToolSocketNews::Called(call) = session.next().await else {
                    panic!("the bridge connects once");
                };
                let request = call.request.clone();
                call.answer(ToolAnswer::taken("Taken."));
                request
            }
        )
    })
    .await;

    for operation in OPERATIONS_OF_THE_OPERATOR_CHANNEL {
        assert!(!offered.iter().any(|tool| tool == operation), "{offered:?}");
    }
    assert_eq!(
        refusals,
        OPERATIONS_OF_THE_OPERATOR_CHANNEL.map(|operation| (
            Some(true),
            format!(
                "the harness offers no tool `{operation}`: its tools are `step_done`, `ask` and \
                 `blocked`"
            )
        ))
    );
    assert_eq!(
        calls_that_reached_the_session,
        ToolRequest {
            tool: "blocked".to_owned(),
            arguments: object(json!({ "reason": "No access." })),
        }
    );
}

#[tokio::test]
async fn call_of_a_tool_reaches_the_socket_of_the_session_and_its_answer_returns() {
    let stage = BridgeStage::new();
    let mut session = ToolSocket::bind(&stage.socket()).unwrap();
    let bridge = stage.bridge().await;
    let arguments = json!({
        "question": "Where does the cursor live?",
        "options": ["In the header", "In the body"],
        "recommended": "In the header",
        "confidence": 0.8,
    });

    let (answers, requests) = soon(async {
        tokio::join!(
            async {
                let taken = bridge
                    .call_tool(call_of("ask", arguments.clone()))
                    .await
                    .unwrap();
                let refused = bridge
                    .call_tool(call_of("step_done", json!({ "summary": "Done." })))
                    .await
                    .unwrap();
                [taken, refused]
            },
            async {
                let ToolSocketNews::BridgeConnected = session.next().await else {
                    panic!("the bridge connects before it calls");
                };
                let ToolSocketNews::Called(first_call) = session.next().await else {
                    panic!("the bridge connects once");
                };
                let first_request = first_call.request.clone();
                first_call.answer(ToolAnswer::taken("The question is passed."));
                let ToolSocketNews::Called(second_call) = session.next().await else {
                    panic!("the bridge connects once");
                };
                let second_request = second_call.request.clone();
                second_call.answer(ToolAnswer::refused("No turn is running."));
                [first_request, second_request]
            }
        )
    })
    .await;

    assert_eq!(
        requests,
        [
            ToolRequest {
                tool: "ask".to_owned(),
                arguments: object(arguments),
            },
            ToolRequest {
                tool: "step_done".to_owned(),
                arguments: object(json!({ "summary": "Done." })),
            },
        ]
    );
    assert_eq!(
        answers
            .iter()
            .map(|answer| (answer.is_error, text_of(answer)))
            .collect::<Vec<_>>(),
        [
            (Some(false), "The question is passed.".to_owned()),
            (Some(true), "No turn is running.".to_owned()),
        ]
    );
}

#[tokio::test]
async fn call_without_a_listening_session_is_an_error_of_the_tool() {
    let stage = BridgeStage::new();
    let bridge = stage.bridge().await;

    let tools = soon(bridge.list_all_tools()).await.unwrap();
    let answer = soon(bridge.call_tool(call_of("step_done", json!({ "summary": "Done." }))))
        .await
        .unwrap();

    assert_eq!(tools.len(), 3);
    assert_eq!(answer.is_error, Some(true));
    let refusal = text_of(&answer);
    assert!(
        refusal.starts_with(&format!(
            "the harness does not listen on {}: ",
            stage.socket().display()
        )),
        "{refusal}"
    );
}

#[tokio::test]
async fn bridge_started_before_the_session_listens_reaches_it_with_the_first_call() {
    let stage = BridgeStage::new();
    let bridge = stage.bridge().await;
    let mut session = ToolSocket::bind(&stage.socket()).unwrap();

    let (answer, news_before_the_call) = soon(async {
        tokio::join!(
            bridge.call_tool(call_of("blocked", json!({ "reason": "No access." }))),
            async {
                let connected = matches!(session.next().await, ToolSocketNews::BridgeConnected);
                let ToolSocketNews::Called(call) = session.next().await else {
                    panic!("the bridge connects once");
                };
                call.answer(ToolAnswer::taken("Taken."));
                connected
            }
        )
    })
    .await;

    assert!(news_before_the_call);
    assert_eq!(text_of(&answer.unwrap()), "Taken.");
}
