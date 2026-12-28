mod sdk_client;

use std::fs;
use std::process::Command;
use std::time::Duration;

use agent_client_protocol::ErrorCode;
use agent_client_protocol::v1::schema::StopReason;
use sdk_client::{Seen, Stage, converse, fake_agent, message, scenario};
use tokio::time::timeout;

const TURN_STAYS_OPEN_FOR: Duration = Duration::from_millis(400);
const PAUSE_BETWEEN_LOOKS: Duration = Duration::from_millis(20);
const REFUSED_TO_START: i32 = 2;

#[tokio::test]
async fn prompt_that_misses_an_expectation_fails_the_turn_and_the_mismatch_is_recorded() {
    let stage = Stage::new();

    let (turn, messages) = converse("expectation", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        let turn = conversation
            .prompt(&session, "Implement something else")
            .await;
        Ok((turn, conversation.messages()))
    })
    .await;

    let refusal = turn.expect_err("turn with a wrong prompt");
    assert!(refusal.message.contains("\"the plan\""), "{refusal:?}");
    assert!(!refusal.message.contains("\"Implement\""), "{refusal:?}");
    assert_eq!(messages, Vec::<String>::new());
    let mismatch = stage
        .state()
        .mismatch_of(1)
        .expect("state of the scenario")
        .expect("record of the mismatch");
    assert!(mismatch.contains("\"the plan\""), "{mismatch}");
    assert!(mismatch.contains("Implement something else"), "{mismatch}");
}

#[tokio::test]
async fn prompt_with_every_expectation_plays_the_turn() {
    let stage = Stage::new();

    let messages = converse("expectation", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        conversation
            .prompt(&session, "Implement the plan of the task")
            .await?;
        Ok(conversation.messages())
    })
    .await;

    assert_eq!(messages, ["Implemented"]);
    assert_eq!(
        stage.state().mismatch_of(1).expect("state of the scenario"),
        None
    );
}

#[tokio::test]
async fn prompt_past_the_last_turn_gets_an_error_instead_of_an_empty_turn() {
    let stage = Stage::new();

    let extra_turn = converse("single_turn", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        conversation.prompt(&session, "First").await?;
        Ok(conversation.prompt(&session, "Second").await)
    })
    .await;

    let refusal = extra_turn.expect_err("turn the scenario does not have");
    assert!(refusal.message.contains("no turn 2"), "{refusal:?}");
    let mismatch = stage
        .state()
        .mismatch_of(2)
        .expect("state of the scenario")
        .expect("record of the mismatch");
    assert!(mismatch.contains("no turn 2"), "{mismatch}");
}

#[tokio::test]
async fn new_process_and_new_session_continue_from_the_next_turn() {
    let stage = Stage::new();

    let messages_of_the_first_process = converse("three_turns", &stage, async |conversation| {
        conversation.initialize().await?;
        let first_session = conversation.new_session(stage.session_directory()).await?;
        conversation
            .prompt(&first_session, "To the first session")
            .await?;
        let second_session = conversation.new_session(stage.session_directory()).await?;
        conversation
            .prompt(&second_session, "To the second session")
            .await?;
        Ok(conversation.messages())
    })
    .await;
    let messages_of_the_second_process = converse("three_turns", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        conversation
            .prompt(&session, "To the second process")
            .await?;
        Ok(conversation.messages())
    })
    .await;

    assert_eq!(messages_of_the_first_process, ["Turn one", "Turn two"]);
    assert_eq!(messages_of_the_second_process, ["Turn three"]);
    let state = stage.state();
    assert_eq!(state.turns_taken().expect("turn counter"), 3);
    assert_eq!(
        state.prompt_of(2).expect("prompt of turn 2"),
        "To the second session"
    );
}

#[tokio::test]
async fn without_load_session_the_capability_is_not_declared_and_loading_is_refused() {
    let stage = Stage::new();
    let session = converse("single_turn", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        conversation.prompt(&session, "Go").await?;
        Ok(session)
    })
    .await;

    let (declared, loading, seen) = converse("single_turn", &stage, async |conversation| {
        let declared = conversation
            .initialize()
            .await?
            .agent_capabilities
            .load_session;
        let loading = conversation
            .load_session(&session, stage.session_directory())
            .await;
        Ok((declared, loading, conversation.seen()))
    })
    .await;

    assert!(!declared);
    let refusal = loading.expect_err("loading without the capability");
    assert_eq!(refusal.code, ErrorCode::METHOD_NOT_FOUND);
    assert_eq!(seen, []);
}

#[test]
fn unknown_action_refuses_to_start_naming_the_field() {
    assert_eq!(
        refusal_to_start_with(&scenario("unknown_action")),
        format!(
            "scenario {}: field `turn[1].action[2].teleport` is not known\n",
            scenario("unknown_action").display()
        )
    );
}

#[test]
fn unknown_field_refuses_to_start_naming_the_field() {
    for (scenario_name, field) in [
        ("unknown_header_field", "resume_session"),
        ("unknown_turn_field", "turn[2].expects"),
        ("unknown_action_field", "turn[1].action[1].write_file.mode"),
        ("unknown_failure_field", "turn[1].action[1].fail.data"),
    ] {
        let refusal = refusal_to_start_with(&scenario(scenario_name));

        assert!(
            refusal.ends_with(&format!("field `{field}` is not known\n")),
            "{scenario_name}: {refusal}"
        );
    }
}

#[test]
fn value_of_a_wrong_kind_refuses_to_start_naming_the_field() {
    let directory = tempfile::tempdir().expect("directory of scenarios");
    for (text, refusal) in [
        ("", "field `load_session` is missing"),
        (
            "load_session = \"yes\"",
            "field `load_session` must be true or false",
        ),
        (
            "load_session = false\ntool_servers = \"sometimes\"",
            "field `tool_servers` must be one of start, ignore",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\n\
             harness_tool = { arguments = { summary = \"Done\" } }",
            "field `turn[1].action[1].harness_tool.tool` is missing",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\n\
             harness_tool = { tool = \"ask\", arguments = \"why\" }",
            "field `turn[1].action[1].harness_tool.arguments` must be a table",
        ),
        (
            "load_session = false\nturn = \"one\"",
            "field `turn` must be a list of tables",
        ),
        (
            "load_session = false\n[[turn]]\nexpect = \"Implement\"",
            "field `turn[1].expect` must be a list of strings",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]",
            "field `turn[1].action[1]` must be a table that names exactly one action",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\nmessage = \"one\"\nhold = true",
            "field `turn[1].action[1]` must be a table that names exactly one action",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\nmessage = 1",
            "field `turn[1].action[1].message` must be a string",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\nsleep = \"long\"",
            "field `turn[1].action[1].sleep` must be a number of milliseconds",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\nsleep = -1",
            "field `turn[1].action[1].sleep` must be a number of milliseconds",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\nhold = false",
            "field `turn[1].action[1].hold` must be true",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\nhang = false",
            "field `turn[1].action[1].hang` must be true",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\nexit = 256",
            "field `turn[1].action[1].exit` must be an exit code from 0 to 255",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\nfail = \"offline\"",
            "field `turn[1].action[1].fail` must be a table",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\nfail = { message = \"Offline\" }",
            "field `turn[1].action[1].fail.code` is missing",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\n\
             fail = { code = \"-32603\", message = \"Offline\" }",
            "field `turn[1].action[1].fail.code` must be an integer error code",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\n\
             fail = { code = 2147483648, message = \"Offline\" }",
            "field `turn[1].action[1].fail.code` must be an integer error code",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\nfail = { code = -32603 }",
            "field `turn[1].action[1].fail.message` is missing",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\n\
             fail = { code = -32603, message = \"Offline\", error_kind = 5 }",
            "field `turn[1].action[1].fail.error_kind` must be a string",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\ntool_call = \"read\"",
            "field `turn[1].action[1].tool_call` must be a table",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\ntool_call = { id = \"read-1\" }",
            "field `turn[1].action[1].tool_call.title` is missing",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\n\
             tool_call = { id = \"read-1\", title = \"Read\", kind = \"peek\" }",
            "field `turn[1].action[1].tool_call.kind` must be one of read, edit, delete, move, \
             search, execute, think, fetch, switch_mode, other",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\n\
             tool_call = { id = \"read-1\", title = \"Read\", status = \"done\" }",
            "field `turn[1].action[1].tool_call.status` must be one of pending, in_progress, \
             completed, failed",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\n\
             request_permission = { id = \"edit-1\", title = \"Edit\" }",
            "field `turn[1].action[1].request_permission.option` is missing",
        ),
        (
            "load_session = false\n[[turn]]\n[[turn.action]]\n\
             [turn.action.request_permission]\nid = \"edit-1\"\ntitle = \"Edit\"\n\
             [[turn.action.request_permission.option]]\nid = \"allow\"\nname = \"Allow\"\n\
             kind = \"allow\"",
            "field `turn[1].action[1].request_permission.option[1].kind` must be one of \
             allow_once, allow_always, reject_once, reject_always",
        ),
    ] {
        let file = directory.path().join("scenario.toml");
        fs::write(&file, text).expect("scenario file");

        assert_eq!(
            refusal_to_start_with(&file),
            format!("scenario {}: {refusal}\n", file.display()),
            "scenario:\n{text}"
        );
    }
}

#[test]
fn file_that_is_absent_or_not_toml_refuses_to_start() {
    let directory = tempfile::tempdir().expect("directory of scenarios");
    let absent = directory.path().join("absent.toml");
    let broken = directory.path().join("broken.toml");
    fs::write(&broken, "load_session = ").expect("scenario file");

    assert!(refusal_to_start_with(&absent).starts_with(&format!(
        "scenario {}: file could not be read: ",
        absent.display()
    )));
    assert!(refusal_to_start_with(&broken).starts_with(&format!(
        "scenario {}: file is not valid TOML: ",
        broken.display()
    )));
}

#[tokio::test]
async fn late_update_arrives_between_the_cancel_and_the_cancelled_answer() {
    let stage = Stage::new();

    let seen = converse("late_update", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        let turn = conversation.prompt(&session, "Work");
        tokio::pin!(turn);
        assert!(timeout(TURN_STAYS_OPEN_FOR, &mut turn).await.is_err());
        conversation.cancel(&session)?;
        turn.await?;
        Ok(conversation.seen())
    })
    .await;

    assert_eq!(
        seen,
        [
            message("Working"),
            Seen::CancelSent,
            message("Sent after the cancel"),
            Seen::TurnEnded(StopReason::Cancelled),
        ]
    );
}

#[tokio::test]
async fn actions_after_the_end_are_played_once_the_turn_is_answered() {
    let stage = Stage::new();

    let seen = converse("words-after-the-turn", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        conversation.prompt(&session, "Work").await?;
        while conversation.messages().len() < 4 {
            tokio::time::sleep(PAUSE_BETWEEN_LOOKS).await;
        }
        Ok(conversation.seen())
    })
    .await;

    assert_eq!(
        seen,
        [
            message("Started a command in the background"),
            Seen::TurnEnded(StopReason::EndTurn),
            message("The background "),
            message("command "),
            message("has finished"),
        ]
    );
}

#[tokio::test]
async fn held_turn_does_not_end_without_a_cancel_and_ends_as_cancelled_with_it() {
    let stage = Stage::new();

    let seen = converse("hold", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        let turn = conversation.prompt(&session, "Hold");
        tokio::pin!(turn);
        assert!(timeout(TURN_STAYS_OPEN_FOR, &mut turn).await.is_err());
        conversation.cancel(&session)?;
        turn.await?;
        Ok(conversation.seen())
    })
    .await;

    assert_eq!(
        seen,
        [
            message("Holding"),
            Seen::CancelSent,
            Seen::TurnEnded(StopReason::Cancelled),
        ]
    );
}

#[tokio::test]
async fn hanging_turn_does_not_answer_the_cancel_and_the_agent_stays_alive() {
    let stage = Stage::new();

    let (session_opened_after_the_cancel, seen) = converse("hang", &stage, async |conversation| {
        conversation.initialize().await?;
        let session = conversation.new_session(stage.session_directory()).await?;
        let turn = conversation.prompt(&session, "Hang");
        tokio::pin!(turn);
        assert!(timeout(TURN_STAYS_OPEN_FOR, &mut turn).await.is_err());
        conversation.cancel(&session)?;
        assert!(timeout(TURN_STAYS_OPEN_FOR, &mut turn).await.is_err());
        let another_session = conversation.new_session(stage.session_directory()).await;
        Ok((another_session, conversation.seen()))
    })
    .await;

    assert!(session_opened_after_the_cancel.is_ok());
    assert_eq!(seen, [message("Hanging"), Seen::CancelSent]);
}

fn refusal_to_start_with(scenario: &std::path::Path) -> String {
    let state = tempfile::tempdir().expect("state directory");
    let run = Command::new(fake_agent())
        .arg("--scenario")
        .arg(scenario)
        .arg("--state")
        .arg(state.path())
        .output()
        .expect("run of the fake agent");

    assert_eq!(run.status.code(), Some(REFUSED_TO_START));
    String::from_utf8(run.stderr).expect("refusal in UTF-8")
}
