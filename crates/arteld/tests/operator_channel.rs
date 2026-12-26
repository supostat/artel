mod daemon_stage;

use std::collections::BTreeMap;
use std::fs;
use std::future::Future;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::Path;

use artel_core::data_directory::DataDirectory;
use artel_core::journal::Journal;
use artel_proto::{
    AgentReach, ClientError, Event, EventFeed, EventKind, KnownCapabilities, ListedProject,
    Occurrence, OperatorClient, PROTOCOL_VERSION,
};
use daemon_stage::{DaemonStage, LONGEST_WAIT, git};
use jiff::Timestamp;
use serde_json::{Value, json};

const REFUSED: i64 = -32000;

struct RawConnection {
    lines_of_the_daemon: BufReader<UnixStream>,
    to_the_daemon: UnixStream,
}

impl RawConnection {
    fn open(stage: &DaemonStage) -> Self {
        let stream = UnixStream::connect(stage.operator_socket()).unwrap();
        stream.set_read_timeout(Some(LONGEST_WAIT)).unwrap();
        Self {
            lines_of_the_daemon: BufReader::new(stream.try_clone().unwrap()),
            to_the_daemon: stream,
        }
    }

    fn answer_to(&mut self, request: Value) -> Value {
        writeln!(self.to_the_daemon, "{request}").unwrap();
        let mut line = String::new();
        self.lines_of_the_daemon.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
}

fn stage() -> DaemonStage {
    DaemonStage::new(env!("CARGO_BIN_EXE_arteld"))
}

async fn within_the_longest_wait<Awaited>(awaited: impl Future<Output = Awaited>) -> Awaited {
    tokio::time::timeout(LONGEST_WAIT, awaited)
        .await
        .expect("the daemon did not answer in time")
}

async fn client_of(stage: &DaemonStage) -> OperatorClient {
    within_the_longest_wait(OperatorClient::connect(&stage.operator_socket()))
        .await
        .unwrap()
}

async fn register(stage: &DaemonStage, project: &str) -> ListedProject {
    let repository = stage.repository(&format!("{project}-repository"));
    within_the_longest_wait(client_of(stage).await.add_project(project, &repository))
        .await
        .unwrap()
}

async fn change_the_settings(stage: &DaemonStage, contents_of_the_template: &str) {
    stage.write_into_data_directory("workflows/default.toml", contents_of_the_template);
    within_the_longest_wait(client_of(stage).await.list_projects())
        .await
        .unwrap();
}

async fn feed_of(
    stage: &DaemonStage,
    only_project: Option<&str>,
    last_seen_sequence_numbers: &[(&str, u64)],
) -> Result<EventFeed, ClientError> {
    let last_seen_sequence_numbers: BTreeMap<String, u64> = last_seen_sequence_numbers
        .iter()
        .map(|(project, last_seen)| ((*project).to_owned(), *last_seen))
        .collect();
    within_the_longest_wait(
        client_of(stage)
            .await
            .subscribe(only_project.map(str::to_owned), last_seen_sequence_numbers),
    )
    .await
}

async fn next_events(feed: &mut EventFeed, count: usize) -> Vec<Event> {
    let mut events = Vec::new();
    for _ in 0..count {
        events.push(within_the_longest_wait(feed.next_event()).await.unwrap());
    }
    events
}

fn places_of(events: &[Event]) -> Vec<(&str, u64)> {
    events
        .iter()
        .map(|event| (event.project.as_str(), event.sequence_number))
        .collect()
}

fn refusal_of<Answer: std::fmt::Debug>(answer: Result<Answer, ClientError>) -> String {
    match answer {
        Err(ClientError::Refused { message }) => message,
        other => panic!("a refusal of the daemon was expected, got {other:?}"),
    }
}

fn mode_of(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn a_client_of_the_same_protocol_version_is_greeted_with_it() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    let mut connection = RawConnection::open(&stage);

    let greeting = connection.answer_to(json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "hello",
        "params": {"protocol_version": PROTOCOL_VERSION},
    }));
    let projects =
        connection.answer_to(json!({"jsonrpc": "2.0", "id": 2, "method": "project.list"}));

    assert_eq!(
        greeting,
        json!({"jsonrpc": "2.0", "id": 1, "result": {"protocol_version": 1}})
    );
    assert_eq!(projects, json!({"jsonrpc": "2.0", "id": 2, "result": []}));
}

#[test]
fn a_client_of_another_protocol_version_is_refused_and_stays_ungreeted() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    let mut connection = RawConnection::open(&stage);

    let refused_greeting = connection.answer_to(json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "hello",
        "params": {"protocol_version": PROTOCOL_VERSION + 1},
    }));
    let refused_operation =
        connection.answer_to(json!({"jsonrpc": "2.0", "id": 2, "method": "project.list"}));

    assert_eq!(refused_greeting["id"], 1);
    assert_eq!(refused_greeting["error"]["code"], REFUSED);
    let message = refused_greeting["error"]["message"].as_str().unwrap();
    assert!(message.contains("protocol version 2"), "{message}");
    assert!(message.contains("speaks version 1"), "{message}");
    assert_eq!(refused_operation["error"]["code"], REFUSED);
}

#[test]
fn an_operation_before_hello_is_refused_and_names_the_missing_greeting() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    let mut connection = RawConnection::open(&stage);

    let refused = connection.answer_to(json!({"jsonrpc": "2.0", "id": 9, "method": "agent.list"}));

    assert_eq!(refused["id"], 9);
    assert_eq!(refused["error"]["code"], REFUSED);
    let message = refused["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("`agent.list` came before `hello`"),
        "{message}"
    );
}

#[tokio::test]
async fn a_branch_that_cannot_be_taken_is_a_refusal_and_not_a_failure_of_the_daemon() {
    let stage = stage();
    stage.write_shared_config(
        "[agents.silent]\nkind = \"acp\"\ncommand = [\"false\"]\n[roles]\nimplement = [\"silent\"]\n",
    );
    stage.write_into_data_directory(
        "workflows/feature.toml",
        "name = \"feature\"\n[[step]]\nid = \"implement\"\ninstruction = \"Implement it.\"\n",
    );
    let _daemon = stage.start_daemon();
    register(&stage, "web").await;
    let repository = stage.root().join("web-repository");
    for branch in ["taken-by-a-task", "open-elsewhere"] {
        git(&repository, &["branch", "--quiet", branch]);
    }
    let own_directory = stage.root().join("own-copy");
    git(
        &repository,
        &[
            "worktree",
            "add",
            "--quiet",
            own_directory.to_str().unwrap(),
            "open-elsewhere",
        ],
    );
    let mut connection = RawConnection::open(&stage);
    connection.answer_to(json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "hello",
        "params": {"protocol_version": PROTOCOL_VERSION},
    }));
    let mut code_of_the_answer_about = |branch: &str| {
        connection.answer_to(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "task.create",
            "params": {
                "project": "web",
                "workflow": "feature",
                "title": "Add the cursor",
                "branch": branch,
            },
        }))["error"]["code"]
            .clone()
    };

    let code_of_the_first_task = code_of_the_answer_about("taken-by-a-task");
    let codes_of_refusals = [
        "taken-by-a-task",
        "no-such-branch",
        "main",
        "open-elsewhere",
    ]
    .map(|branch| (branch, code_of_the_answer_about(branch)));

    assert_eq!(code_of_the_first_task, Value::Null);
    for (branch, code) in codes_of_refusals {
        assert_eq!(code, REFUSED, "{branch}");
    }
}

#[test]
fn a_line_that_is_not_a_request_gets_an_error_and_the_connection_goes_on() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    let mut connection = RawConnection::open(&stage);

    let unparsed = connection.answer_to(json!("not a request"));
    let unknown = connection.answer_to(json!({"jsonrpc": "2.0", "id": 3, "method": "project.fly"}));
    let greeting = connection.answer_to(json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "hello",
        "params": {"protocol_version": PROTOCOL_VERSION},
    }));

    assert_eq!(unparsed["error"]["code"], -32600);
    assert_eq!(unparsed["id"], Value::Null);
    assert_eq!(unknown["error"]["code"], -32601);
    assert_eq!(greeting["result"]["protocol_version"], 1);
}

#[test]
fn the_operator_socket_and_its_directory_are_open_to_the_owner_only() {
    let stage = stage();
    let _daemon = stage.start_daemon();

    assert_eq!(mode_of(&stage.operator_socket()), 0o600);
    assert_eq!(mode_of(&stage.data_directory().join("run")), 0o700);
}

#[tokio::test]
async fn a_second_daemon_on_the_same_data_directory_refuses_to_start() {
    let stage = stage();
    let _first_daemon = stage.start_daemon();

    let second_daemon = stage.daemon_that_does_not_start();

    assert!(!second_daemon.status.success());
    assert!(
        second_daemon
            .printed_errors
            .contains("another arteld already serves this data directory"),
        "{}",
        second_daemon.printed_errors
    );
    assert!(
        second_daemon.printed_errors.contains("run/arteld.lock"),
        "{}",
        second_daemon.printed_errors
    );
    let projects = within_the_longest_wait(client_of(&stage).await.list_projects())
        .await
        .unwrap();
    assert_eq!(projects, []);
}

#[test]
fn a_socket_path_longer_than_the_system_allows_stops_the_start() {
    let stage = stage();
    let data_directory_with_a_long_name = stage.root().join("d".repeat(100));
    stage.write_shared_config_with_data_in(&data_directory_with_a_long_name, "");

    let daemon = stage.daemon_that_does_not_start();

    assert!(!daemon.status.success());
    assert!(
        daemon.printed_errors.contains("run/operator.sock takes"),
        "{}",
        daemon.printed_errors
    );
    assert!(
        daemon.printed_errors.contains("choose a shorter data_dir"),
        "{}",
        daemon.printed_errors
    );
    assert!(!data_directory_with_a_long_name.exists());
}

#[test]
fn sigterm_and_sigint_end_the_daemon_with_success_and_remove_the_socket() {
    let stage = stage();

    for signal in ["TERM", "INT"] {
        let daemon = stage.start_daemon();

        let exit = daemon.stop_with(signal);

        assert!(
            exit.status.success(),
            "after {signal}: {} {}",
            exit.status,
            exit.printed_errors
        );
        assert!(!stage.operator_socket().exists(), "after {signal}");
    }
}

#[tokio::test]
async fn a_subscription_replays_the_journal_after_the_cursor_and_then_follows_it_without_repeats() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    register(&stage, "demo").await;
    change_the_settings(&stage, "first").await;
    change_the_settings(&stage, "second").await;
    change_the_settings(&stage, "third").await;

    let mut feed = feed_of(&stage, Some("demo"), &[("demo", 2)]).await.unwrap();
    let journal_end_at_subscription = feed.journal_ends_at_subscription().clone();
    let replayed = next_events(&mut feed, 3).await;
    change_the_settings(&stage, "fourth").await;
    change_the_settings(&stage, "fifth").await;
    let followed = next_events(&mut feed, 2).await;
    drop(feed);
    let mut feed_after_the_reconnect = feed_of(&stage, Some("demo"), &[("demo", 6)]).await.unwrap();
    let replayed_after_the_reconnect = next_events(&mut feed_after_the_reconnect, 1).await;
    change_the_settings(&stage, "sixth").await;
    let followed_after_the_reconnect = next_events(&mut feed_after_the_reconnect, 1).await;

    let journal_on_disk = stage.events_of("demo");
    assert_eq!(
        journal_end_at_subscription,
        BTreeMap::from([("demo".to_owned(), 5)])
    );
    assert_eq!(replayed, journal_on_disk[2..5]);
    assert_eq!(followed, journal_on_disk[5..7]);
    assert_eq!(replayed_after_the_reconnect, journal_on_disk[6..7]);
    assert_eq!(followed_after_the_reconnect, journal_on_disk[7..8]);
    assert_eq!(
        places_of(&journal_on_disk),
        (1..=8).map(|seq| ("demo", seq)).collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn a_subscription_to_every_project_keeps_its_own_cursor_for_each() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    register(&stage, "alpha").await;
    register(&stage, "beta").await;
    change_the_settings(&stage, "first").await;

    let mut feed = feed_of(&stage, None, &[("alpha", 3), ("beta", 1)])
        .await
        .unwrap();
    let journal_ends = feed.journal_ends_at_subscription().clone();
    let replayed = next_events(&mut feed, 3).await;
    let mut feed_of_beta = feed_of(&stage, Some("beta"), &[]).await.unwrap();
    let whole_journal_of_beta = next_events(&mut feed_of_beta, 3).await;
    change_the_settings(&stage, "second").await;
    let followed = next_events(&mut feed, 2).await;
    let followed_in_beta = next_events(&mut feed_of_beta, 1).await;

    assert_eq!(
        journal_ends,
        BTreeMap::from([("alpha".to_owned(), 4), ("beta".to_owned(), 3)])
    );
    assert_eq!(
        places_of(&replayed),
        [("alpha", 4), ("beta", 2), ("beta", 3)]
    );
    assert_eq!(
        places_of(&whole_journal_of_beta),
        [("beta", 1), ("beta", 2), ("beta", 3)]
    );
    assert_eq!(places_of(&followed), [("alpha", 5), ("beta", 4)]);
    assert_eq!(places_of(&followed_in_beta), [("beta", 4)]);
}

#[tokio::test]
async fn a_subscription_with_an_impossible_cursor_is_refused() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    register(&stage, "demo").await;

    let past_the_end = feed_of(&stage, Some("demo"), &[("demo", 3)]).await;
    let of_unknown_project = feed_of(&stage, Some("ghost"), &[]).await;
    let cursor_of_unknown_project = feed_of(&stage, None, &[("ghost", 1)]).await;
    let cursor_outside_the_subscription = feed_of(&stage, Some("demo"), &[("other", 1)]).await;

    let past_the_end = refusal_of(past_the_end.map(|_| ()));
    assert!(past_the_end.contains("ends at event 2"), "{past_the_end}");
    assert!(past_the_end.contains("position 3"), "{past_the_end}");
    assert_eq!(
        refusal_of(of_unknown_project.map(|_| ())),
        "project `ghost` is not registered"
    );
    assert_eq!(
        refusal_of(cursor_of_unknown_project.map(|_| ())),
        "project `ghost` is not registered"
    );
    let cursor_outside_the_subscription = refusal_of(cursor_outside_the_subscription.map(|_| ()));
    assert!(
        cursor_outside_the_subscription.contains("leaves that project out"),
        "{cursor_outside_the_subscription}"
    );
}

#[tokio::test]
async fn a_registered_project_is_listed_written_to_the_config_and_opens_its_journal() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    let repository = stage.repository("demo-repository");
    let mut client = client_of(&stage).await;

    let registered = within_the_longest_wait(client.add_project("demo", &repository))
        .await
        .unwrap();
    let listed = within_the_longest_wait(client.list_projects())
        .await
        .unwrap();

    let expected = ListedProject {
        name: "demo".to_owned(),
        path: repository.clone(),
    };
    assert_eq!(registered, expected);
    assert_eq!(listed, [expected]);
    assert_eq!(
        stage.shared_config(),
        format!(
            "data_dir = {:?}\n\n[projects.demo]\npath = {repository:?}\n",
            stage.data_directory()
        )
    );
    let kinds = stage.kinds_of("demo");
    assert_eq!(
        kinds[0],
        EventKind::ProjectRegistered {
            path: repository.to_str().unwrap().to_owned()
        }
    );
    assert!(
        matches!(
            &kinds[1],
            EventKind::SettingsChanged {
                shared_config_sha256: Some(_)
            }
        ),
        "{kinds:?}"
    );
    assert_eq!(kinds.len(), 2);
}

#[tokio::test]
async fn registering_a_project_keeps_the_comments_and_the_layout_of_the_shared_config() {
    let stage = stage();
    let written_by_hand = "\n# agents of this machine\n[agents.claude]   # the main one\nkind = \"acp\"\ncommand = [\n    \"claude-acp\",\n    \"--stdio\",\n]\n\n[projects.older]   # registered by hand\npath = \"/work/older\"\n";
    stage.write_shared_config(written_by_hand);
    let config_before = stage.shared_config();
    let _daemon = stage.start_daemon();
    let repository = stage.repository("demo-repository");

    within_the_longest_wait(client_of(&stage).await.add_project("demo", &repository))
        .await
        .unwrap();

    assert_eq!(
        stage.shared_config(),
        format!("{config_before}\n[projects.demo]\npath = {repository:?}\n")
    );
}

#[tokio::test]
async fn a_project_that_cannot_be_registered_is_refused_and_the_config_stays_as_it_was() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    let repository = stage.repository("demo-repository");
    let directory_inside_the_repository = repository.join("docs");
    let plain_directory = stage.root().join("plain-directory");
    fs::create_dir_all(&directory_inside_the_repository).unwrap();
    fs::create_dir_all(&plain_directory).unwrap();
    let mut client = client_of(&stage).await;
    within_the_longest_wait(client.add_project("demo", &repository))
        .await
        .unwrap();
    let config_before = stage.shared_config();
    let other_repository = stage.repository("other-repository");

    let not_a_repository = client.add_project("plain", &plain_directory).await;
    let inside_a_repository = client
        .add_project("docs", &directory_inside_the_repository)
        .await;
    let missing_directory = client
        .add_project("missing", &stage.root().join("missing-directory"))
        .await;
    let relative_path = client
        .add_project("relative", Path::new("demo-repository"))
        .await;
    let taken_name = client.add_project("demo", &other_repository).await;
    let registered_repository = client.add_project("twin", &repository).await;
    let name_with_a_separator = client.add_project("nested/name", &other_repository).await;

    let not_a_repository = refusal_of(not_a_repository);
    assert!(
        not_a_repository.ends_with("plain-directory is not the working tree of a git repository"),
        "{not_a_repository}"
    );
    let inside_a_repository = refusal_of(inside_a_repository);
    assert!(
        inside_a_repository.contains("register the root of the repository"),
        "{inside_a_repository}"
    );
    let missing_directory = refusal_of(missing_directory);
    assert!(
        missing_directory.contains("is not the working tree of a git repository"),
        "{missing_directory}"
    );
    assert_eq!(
        refusal_of(relative_path),
        "project path demo-repository is not absolute"
    );
    assert_eq!(
        refusal_of(taken_name),
        "project `demo` is already registered"
    );
    let registered_repository = refusal_of(registered_repository);
    assert!(
        registered_repository.ends_with("is already registered as project `demo`"),
        "{registered_repository}"
    );
    let name_with_a_separator = refusal_of(name_with_a_separator);
    assert!(
        name_with_a_separator.contains("nested/name"),
        "{name_with_a_separator}"
    );
    assert_eq!(stage.shared_config(), config_before);
    assert_eq!(
        within_the_longest_wait(client.list_projects())
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn agents_are_listed_with_their_reach_and_the_capabilities_last_seen_in_the_journals() {
    let stage = stage();
    stage.write_shared_config(
        "\n[agents.claude]\nkind = \"acp\"\ncommand = [\"claude-acp\", \"--stdio\"]\nargs = [\"--no-memory\"]\nmodel = \"opus\"\nenv = [\"HOME\"]\n\n[agents.local-small]\nkind = \"model\"\nendpoint = \"http://localhost:11434\"\nkey_env = \"MODEL_KEY\"\n\n[projects.demo]\npath = \"/work/demo\"\n",
    );
    let data_directory = DataDirectory::initialize(stage.data_directory()).unwrap();
    let earlier: Timestamp = "2026-12-20T10:00:00Z".parse().unwrap();
    let later: Timestamp = "2026-12-21T10:00:00Z".parse().unwrap();
    let mut journal =
        Journal::open(&data_directory.project_directory("demo").unwrap(), earlier).unwrap();
    for (declared_at, load_session, modes) in [
        (later, true, vec!["code".to_owned(), "ask".to_owned()]),
        (earlier, false, vec![]),
    ] {
        journal
            .append(Occurrence {
                agent: Some("claude".to_owned()),
                ..Occurrence::new(
                    declared_at,
                    EventKind::AgentCapabilities {
                        load_session,
                        mcp_http: true,
                        mcp_sse: false,
                        modes,
                    },
                )
            })
            .unwrap();
    }
    drop(journal);
    let _daemon = stage.start_daemon();

    let agents = within_the_longest_wait(client_of(&stage).await.list_agents())
        .await
        .unwrap();

    assert_eq!(agents.len(), 2);
    assert_eq!(agents[0].name, "claude");
    assert_eq!(agents[0].model.as_deref(), Some("opus"));
    assert_eq!(
        agents[0].reach,
        AgentReach::Acp {
            command: vec![
                "claude-acp".to_owned(),
                "--stdio".to_owned(),
                "--no-memory".to_owned()
            ],
            env: vec!["HOME".to_owned()],
        }
    );
    assert_eq!(
        agents[0].capabilities,
        Some(KnownCapabilities {
            declared_at: later,
            load_session: true,
            mcp_http: true,
            mcp_sse: false,
            modes: vec!["code".to_owned(), "ask".to_owned()],
        })
    );
    assert_eq!(agents[1].name, "local-small");
    assert_eq!(
        agents[1].reach,
        AgentReach::Model {
            endpoint: "http://localhost:11434".to_owned(),
            key_env: Some("MODEL_KEY".to_owned()),
        }
    );
    assert_eq!(agents[1].capabilities, None);
}
