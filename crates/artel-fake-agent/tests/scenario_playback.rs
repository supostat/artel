mod sdk_client;

use std::fs;
use std::time::{Duration, Instant};

use agent_client_protocol::Error;
use agent_client_protocol::v1::schema::{
    ContentBlock, ContentChunk, Diff, PermissionOptionKind, SessionId, SessionUpdate, StopReason,
    ToolCallContent, ToolCallLocation, ToolCallStatus, ToolKind,
};
use artel_fake_agent::workspace_binary;
use sdk_client::{Seen, Stage, converse, message};
use tokio::time::timeout;

const TURN_STAYS_OPEN_FOR: Duration = Duration::from_millis(400);

#[tokio::test]
async fn messages_of_a_turn_arrive_in_order_before_the_turn_ends() {
    let stage = Stage::new();

    let seen = converse("two_messages", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        conversation.prompt(&session, "Go").await?;
        Ok(conversation.seen())
    })
    .await;

    assert_eq!(
        seen,
        [
            message("First part"),
            message("Second part"),
            Seen::TurnEnded(StopReason::EndTurn),
        ]
    );
}

#[tokio::test]
async fn tool_calls_arrive_with_their_title_kind_and_status() {
    let stage = Stage::new();

    let tool_calls = converse("tool_calls", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        conversation.prompt(&session, "Go").await?;
        Ok(conversation.tool_calls())
    })
    .await;

    let described: Vec<_> = tool_calls
        .iter()
        .map(|tool_call| {
            (
                &*tool_call.tool_call_id.0,
                tool_call.title.as_str(),
                tool_call.kind,
                tool_call.status,
            )
        })
        .collect();
    assert_eq!(
        described,
        [
            (
                "read-1",
                "Read README.md",
                ToolKind::Read,
                ToolCallStatus::Completed
            ),
            (
                "search-1",
                "Search for usages",
                ToolKind::Search,
                ToolCallStatus::InProgress
            ),
            (
                "plain-1",
                "Think it over",
                ToolKind::Other,
                ToolCallStatus::Completed
            ),
        ]
    );
}

#[tokio::test]
async fn written_file_is_on_disk_and_reported_as_a_diff() {
    let stage = Stage::new();
    let file = stage.session_directory().join("notes/plan.txt");

    let (first, content_after_first, second) =
        converse("write_file", &stage, async |conversation| {
            conversation.initialize().await?;
            let session = conversation.new_session(stage.session_directory()).await?;
            conversation.prompt(&session, "Write").await?;
            let first = conversation.tool_calls();
            let content_after_first = fs::read_to_string(&file).expect("written file");
            conversation.prompt(&session, "Rewrite").await?;
            Ok((first, content_after_first, conversation.tool_calls()))
        })
        .await;

    assert_eq!(content_after_first, "first\n");
    assert_eq!(
        fs::read_to_string(&file).expect("rewritten file"),
        "second\n"
    );
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].kind, ToolKind::Edit);
    assert_eq!(first[0].status, ToolCallStatus::Completed);
    assert_eq!(first[0].locations, [ToolCallLocation::new(&file)]);
    assert_eq!(
        first[0].content,
        [ToolCallContent::from(Diff::new(&file, "first\n"))]
    );
    assert_eq!(
        second[1].content,
        [ToolCallContent::from(
            Diff::new(&file, "second\n").old_text("first\n".to_owned())
        )]
    );
    assert_ne!(first[0].tool_call_id, second[1].tool_call_id);
}

#[tokio::test]
async fn command_runs_in_the_session_directory_and_reports_its_output_and_exit_code() {
    let stage = Stage::new();

    let tool_calls = converse("run_command", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        conversation.prompt(&session, "Run").await?;
        Ok(conversation.tool_calls())
    })
    .await;

    let directory_of_the_command =
        fs::read_to_string(stage.session_directory().join("where.txt")).expect("trace of pwd");
    assert_eq!(
        fs::canonicalize(directory_of_the_command.trim()).expect("directory of the command"),
        fs::canonicalize(stage.session_directory()).expect("session directory")
    );
    let described: Vec<_> = tool_calls
        .iter()
        .map(|tool_call| {
            (
                tool_call.title.as_str(),
                tool_call.kind,
                tool_call.status,
                tool_call.content.clone(),
                tool_call.raw_output.clone(),
            )
        })
        .collect();
    assert_eq!(
        described,
        [
            (
                "echo shown; pwd > where.txt",
                ToolKind::Execute,
                ToolCallStatus::Completed,
                vec![ToolCallContent::from(ContentBlock::from("shown\n"))],
                Some(serde_json::json!({ "exit_code": 0 })),
            ),
            (
                "echo broken >&2; exit 3",
                ToolKind::Execute,
                ToolCallStatus::Failed,
                vec![ToolCallContent::from(ContentBlock::from("broken\n"))],
                Some(serde_json::json!({ "exit_code": 3 })),
            ),
        ]
    );
}

#[tokio::test]
async fn permission_request_carries_the_tool_call_and_the_answer_reaches_the_agent() {
    let stage = Stage::new();

    let (stop_reason, requests, messages) = converse("permission", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        conversation.answer_permissions_with("allow");
        let stop_reason = conversation.prompt(&session, "Edit").await?;
        Ok((
            stop_reason,
            conversation.permission_requests(),
            conversation.messages(),
        ))
    })
    .await;

    assert_eq!(stop_reason, StopReason::EndTurn);
    assert_eq!(requests.len(), 1);
    let tool_call = &requests[0].tool_call;
    assert_eq!(&*tool_call.tool_call_id.0, "edit-1");
    assert_eq!(tool_call.fields.title.as_deref(), Some("Edit notes.txt"));
    assert_eq!(tool_call.fields.kind, Some(ToolKind::Edit));
    assert_eq!(tool_call.fields.status, Some(ToolCallStatus::Pending));
    assert_eq!(
        tool_call.fields.locations,
        Some(vec![
            ToolCallLocation::new(stage.session_directory().join("notes.txt")),
            ToolCallLocation::new(stage.session_directory().join("../outside.txt")),
        ])
    );
    let options: Vec<_> = requests[0]
        .options
        .iter()
        .map(|option| (&*option.option_id.0, option.name.as_str(), option.kind))
        .collect();
    assert_eq!(
        options,
        [
            ("allow", "Allow once", PermissionOptionKind::AllowOnce),
            ("reject", "Reject", PermissionOptionKind::RejectOnce),
        ]
    );
    assert_eq!(
        messages,
        ["permission edit-1: allow", "After the permission"]
    );
}

#[tokio::test]
async fn permission_request_closed_by_a_cancel_ends_the_turn_as_cancelled() {
    let stage = Stage::new();

    let seen = converse("permission", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        let turn = conversation.prompt(&session, "Edit");
        tokio::pin!(turn);
        assert!(timeout(TURN_STAYS_OPEN_FOR, &mut turn).await.is_err());
        conversation.cancel(&session)?;
        conversation.answer_open_permissions_as_cancelled()?;
        turn.await?;
        Ok(conversation.seen())
    })
    .await;

    assert!(matches!(seen[0], Seen::PermissionRequest(_)));
    assert_eq!(
        seen[1..],
        [
            Seen::CancelSent,
            message("permission edit-1: cancelled"),
            Seen::TurnEnded(StopReason::Cancelled),
        ]
    );
}

#[tokio::test]
async fn turn_whose_permission_request_was_cancelled_waits_for_the_cancel_itself() {
    let stage = Stage::new();

    let seen = converse("permission", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        let turn = conversation.prompt(&session, "Edit");
        tokio::pin!(turn);
        assert!(timeout(TURN_STAYS_OPEN_FOR, &mut turn).await.is_err());
        conversation.answer_open_permissions_as_cancelled()?;
        assert!(timeout(TURN_STAYS_OPEN_FOR, &mut turn).await.is_err());
        conversation.cancel(&session)?;
        turn.await?;
        Ok(conversation.seen())
    })
    .await;

    assert!(matches!(seen[0], Seen::PermissionRequest(_)));
    assert_eq!(
        seen[1..],
        [
            message("permission edit-1: cancelled"),
            Seen::CancelSent,
            Seen::TurnEnded(StopReason::Cancelled),
        ]
    );
}

#[tokio::test]
async fn sleep_delays_the_rest_of_the_turn() {
    let stage = Stage::new();

    let (waited, messages) = converse("sleep", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        let started = Instant::now();
        conversation.prompt(&session, "Rest").await?;
        Ok((started.elapsed(), conversation.messages()))
    })
    .await;

    assert!(waited >= Duration::from_millis(400), "waited {waited:?}");
    assert_eq!(messages, ["Rested"]);
}

#[tokio::test]
async fn exit_ends_the_process_with_its_code_after_the_earlier_updates_are_delivered() {
    let stage = Stage::new();

    let (turn, messages, exit_code) = converse("exit", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        let turn = conversation.prompt(&session, "Die").await;
        Ok((
            turn,
            conversation.messages(),
            conversation.exit_code().await,
        ))
    })
    .await;

    assert!(turn.is_err(), "turn ended with {turn:?}");
    assert_eq!(messages, ["Before the exit"]);
    assert_eq!(exit_code, Some(7));
}

#[tokio::test]
async fn failed_turn_answers_with_the_given_error_and_the_session_goes_on() {
    let stage = Stage::new();

    let (with_a_kind, without_a_kind, next_turn, messages) =
        converse("failed-turns", &stage, async |conversation| {
            conversation.initialize().await?;
            let session = conversation.new_session(stage.session_directory()).await?;
            let with_a_kind = conversation.prompt(&session, "Work").await;
            let without_a_kind = conversation.prompt(&session, "Work").await;
            let next_turn = conversation.prompt(&session, "Go on").await?;
            Ok((
                with_a_kind,
                without_a_kind,
                next_turn,
                conversation.messages(),
            ))
        })
        .await;

    assert_eq!(
        with_a_kind,
        Err(Error::new(-32603, "API Error: Connection refused")
            .data(serde_json::json!({ "errorKind": "server_error" })))
    );
    assert_eq!(
        without_a_kind,
        Err(Error::new(-32000, "Authentication required"))
    );
    assert_eq!(next_turn, StopReason::EndTurn);
    assert_eq!(messages, ["Before the failure", "Working again"]);
}

#[tokio::test]
async fn cancelled_turn_ends_as_cancelled_instead_of_failing() {
    let stage = Stage::new();

    let turn = converse("failure-after-a-cancel", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        let turn = conversation.prompt(&session, "Hold");
        tokio::pin!(turn);
        assert!(timeout(TURN_STAYS_OPEN_FOR, &mut turn).await.is_err());
        conversation.cancel(&session)?;
        Ok(turn.await)
    })
    .await;

    assert_eq!(turn, Ok(StopReason::Cancelled));
}

#[tokio::test]
async fn loaded_session_replays_its_history_before_the_answer_and_goes_on() {
    let stage = Stage::new();
    let session = converse("loadable_session", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        conversation.prompt(&session, "Question one").await?;
        Ok(session)
    })
    .await;

    let (declared, replayed, messages_after_the_next_turn) =
        converse("loadable_session", &stage, async |conversation| {
            let declared = conversation
                .initialize()
                .await?
                .agent_capabilities
                .load_session;
            conversation
                .load_session(&session, stage.session_directory())
                .await?;
            let replayed = conversation.seen();
            conversation.prompt(&session, "Question two").await?;
            Ok((declared, replayed, conversation.messages()))
        })
        .await;

    assert!(declared);
    assert_eq!(replayed.len(), 3);
    assert_eq!(
        replayed[0],
        Seen::Update(SessionUpdate::UserMessageChunk(ContentChunk::new(
            ContentBlock::from("Question one")
        )))
    );
    assert_eq!(replayed[1], message("Answer one"));
    assert!(matches!(
        &replayed[2],
        Seen::Update(SessionUpdate::ToolCall(tool_call)) if &*tool_call.tool_call_id.0 == "read-1"
    ));
    assert_eq!(messages_after_the_next_turn, ["Answer one", "Answer two"]);
}

#[tokio::test]
async fn only_a_session_the_agent_opened_is_loaded() {
    let stage = Stage::new();
    converse("loadable_session", &stage, async |conversation| {
        conversation.initialize().await?;
        conversation.new_session(stage.session_directory()).await
    })
    .await;
    fs::write(stage.state_directory().join("stray.history"), "").expect("file beside the state");

    let loadings = converse("loadable_session", &stage, async |conversation| {
        conversation.initialize().await?;
        let mut loadings = Vec::new();
        for session in ["session-9", "session-01", "stray"] {
            loadings.push((
                session,
                conversation
                    .load_session(&SessionId::new(session), stage.session_directory())
                    .await,
            ));
        }
        Ok(loadings)
    })
    .await;

    for (session, loading) in loadings {
        assert!(
            loading.is_err(),
            "loading of {session} ended with {loading:?}"
        );
    }
}

#[tokio::test]
async fn prompt_to_a_session_that_is_not_open_is_refused_without_taking_a_turn() {
    let stage = Stage::new();

    let turn = converse("single_turn", &stage, async |conversation| {
        conversation.initialize().await?;
        Ok(conversation
            .prompt(&SessionId::new("session-1"), "Go")
            .await)
    })
    .await;

    assert!(turn.is_err(), "turn ended with {turn:?}");
    assert_eq!(stage.state().turns_taken().expect("turn counter"), 0);
}

#[tokio::test]
async fn second_prompt_during_a_turn_is_refused_without_taking_a_turn() {
    let stage = Stage::new();

    let second = converse("hold", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        let turn = conversation.prompt(&session, "Hold");
        tokio::pin!(turn);
        assert!(timeout(TURN_STAYS_OPEN_FOR, &mut turn).await.is_err());
        let second = conversation.prompt(&session, "Again").await;
        conversation.cancel(&session)?;
        turn.await?;
        Ok(second)
    })
    .await;

    assert!(second.is_err(), "second turn ended with {second:?}");
    assert_eq!(stage.state().turns_taken().expect("turn counter"), 1);
}

#[test]
fn binary_of_a_workspace_package_is_built_and_found() {
    let binary =
        workspace_binary("artel-fake-agent", "artel-fake-agent").expect("binary of the fake agent");

    assert!(binary.is_file(), "{} is not a file", binary.display());
    assert_eq!(
        binary.file_stem().and_then(|name| name.to_str()),
        Some("artel-fake-agent")
    );
}

#[test]
fn binary_that_the_package_lacks_is_an_error_naming_it() {
    let refusal = workspace_binary("artel-fake-agent", "no-such-binary")
        .expect_err("binary that does not exist");

    let refusal = refusal.to_string();
    assert!(refusal.contains("`no-such-binary`"), "{refusal}");
    assert!(refusal.contains("`artel-fake-agent`"), "{refusal}");
}
