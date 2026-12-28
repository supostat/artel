#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod operator_calls;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::collections::BTreeMap;
use std::fs;
use std::process::Command;

use artel_proto::{Event, EventKind, PROTOCOL_VERSION};
use daemon_stage::raw_connection::REFUSED;
use daemon_stage::{DaemonStage, write};
use operator_calls::{OperatorCall, let_go, pid_written_by, write_the_programs_of_the_caller};
use rustix::process::{Pid, Signal, getpgid};
use serde_json::{Value, json};
use task_console::{TASK, artel, artel_beside, arteld, printed_by};
use task_stage::{SCRIPTED_AGENT, TaskStage, events_named, name_of, process_is_alive, wait_until};

const PARSE_ERROR: i64 = -32700;

const AGENT_OF_THE_TASK: &str = "agent `scripted` of task web/1 started this command";
const COMMAND_OF_THE_TASK: &str = "a command of the project in task web/1 started this command";

const STEP_FOR_THE_HUMAN: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
approve = true
"#;

const STEP_WITH_EVERY_COMMAND: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
when = ["call-artel condition task list"]
gate = ["call-artel gate review approve web/1"]
"#;

const STEP_WITH_A_GATE_THAT_APPROVES: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["call-artel gate review approve web/1"]
"#;

const EVERY_COMMAND_OF_THE_PROJECT: &str = r#"
[worktree]
setup = ["call-artel setup project list"]
teardown = ["call-artel teardown task show web/1"]

[gate]
quick = ["call-artel quick task skip web/1"]
count = "call-artel count task stop web/1; echo 1"
"#;

const DESCENDANTS_LEFT_BEHIND: &str = "\
echo $$ > \"$(dirname \"$0\")/../parent.pid\"
descendant in-the-group-of-the-agent > /dev/null 2>&1 &
bash -c 'set -m; descendant in-its-own-group > /dev/null 2>&1 &'";

const DESCENDANT: &str = "\
echo $$ > \"$(dirname \"$0\")/../$1.pid\"
for moment in review end-of-the-task end-of-the-project; do
    wait-for \"$moment\" || exit 1
    call-artel \"$1-at-the-$moment\" review approve web/1
done";

const STEP_OF_THE_NEIGHBOUR: &str = r#"
[[step]]
id = "review"
role = "review"
instruction = "Review the feature."
"#;

const TWO_STEPS: &str = r#"
[[step]]
id = "plan"
instruction = "Write the plan."

[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const LINES_SENT_ONE_BY_ONE: &str = r#"exec perl -MIO::Socket::UNIX -e '
  my $daemon = IO::Socket::UNIX->new(Peer => shift) or die "no connection: $!";
  for my $line (@ARGV) {
    print $daemon "$line\n";
    print scalar <$daemon>;
  }
' "$@""#;

const LINE_LEFT_WITHOUT_WAITING_FOR_THE_ANSWER: &str = r#"
  my $daemon = IO::Socket::UNIX->new(Peer => shift) or die "no connection: $!";
  print $daemon shift, "\n";
"#;

const GIT_THAT_CALLS_ARTEL_FOR_THE_FIRST_CHECKPOINT: &str = r#"PATH=${PATH#*:}
case "$*" in
  "update-ref refs/checkpoints/1/1 "* | *" update-ref refs/checkpoints/1/1 "*)
    "$(dirname "$0")/call-artel" git review approve web/1
    ;;
esac
exec git "$@""#;

fn stage_with_the_agent(scenario: &str, commands_of_the_agent: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(arteld(), scenario);
    write_the_programs_of_the_caller(&stage.stage, &stage.stage);
    stage
        .stage
        .write_program("commands-of-the-agent", commands_of_the_agent);
    stage
}

fn create_the_task(stage: &TaskStage, steps: &str) {
    stage.write_workflow("feature", steps);
    printed_by(
        stage,
        &["project", "add", "web", "web-repository", "--no-check"],
    );
    printed_by(
        stage,
        &["task", "create", "web", "feature", "Add the cursor"],
    );
}

fn operation_of(event: &Event) -> Option<&str> {
    match &event.occurrence.kind {
        EventKind::OperatorChannelRefused { operation } => Some(operation),
        _ => None,
    }
}

fn refusals_among(events: &[Event]) -> Vec<Value> {
    events
        .iter()
        .filter_map(|event| {
            let occurrence = &event.occurrence;
            Some(json!([
                operation_of(event)?,
                occurrence.task,
                occurrence.step,
                occurrence.role,
                occurrence.agent,
            ]))
        })
        .collect()
}

fn refusal_of_the_agent(operation: &str) -> Value {
    json!([operation, 1, "implement", "implement", SCRIPTED_AGENT])
}

fn moment_of_the_last_refusal_of(operation: &str, events: &[Event]) -> String {
    events
        .iter()
        .rfind(|event| operation_of(event) == Some(operation))
        .unwrap()
        .occurrence
        .time
        .to_string()
}

fn refused_lines_of(shown: &str) -> Vec<&str> {
    shown
        .lines()
        .filter(|line| line.starts_with("refused\t"))
        .collect()
}

fn pid_of_the_agent(events: &[Event]) -> u32 {
    events
        .iter()
        .find_map(|event| match event.occurrence.kind {
            EventKind::AgentStarted { pid, .. } => Some(pid),
            _ => None,
        })
        .unwrap()
}

fn group_of(pid: u32) -> Pid {
    getpgid(Pid::from_raw(i32::try_from(pid).unwrap())).unwrap()
}

fn register_beside(stage: &DaemonStage, project: &str) {
    let repository = stage.repository(&format!("{project}-repository"));
    let registered = artel_beside(
        stage,
        &[
            "project",
            "add",
            project,
            repository.to_str().unwrap(),
            "--no-check",
        ],
    );
    assert_eq!(registered.exit_code, Some(0), "{}", registered.errors);
}

#[test]
fn agent_without_its_name_is_refused_every_operation_and_its_step_waits_for_the_human() {
    let stage = stage_with_the_agent(
        "operator-channel",
        "wait-for the-settings-to-change || exit 1\n\
         call-artel first-approval review approve web/1\n\
         call-artel second-approval review approve web/1\n\
         call-artel list task list\n\
         call-artel feed feed",
    );
    create_the_task(&stage, STEP_FOR_THE_HUMAN);
    stage.events_with(1, "turn_started");
    let settings_changed_before = events_named(&stage.events(), "settings_changed").len();

    stage.write_workflow("another", STEP_FOR_THE_HUMAN);
    let_go(&stage.stage, "the-settings-to-change");
    stage.events_with_attention(1, "approval");

    let events = stage.events();
    for call in ["first-approval", "second-approval", "list", "feed"] {
        assert_eq!(
            OperatorCall::named(&stage.stage, call),
            OperatorCall::refused_because(AGENT_OF_THE_TASK),
            "{call}"
        );
    }
    assert_eq!(
        refusals_among(&events),
        [
            refusal_of_the_agent("review.approve"),
            refusal_of_the_agent("review.approve"),
            refusal_of_the_agent("task.list"),
            refusal_of_the_agent("events.subscribe"),
        ]
    );
    assert!(events_named(&events, "step_approved").is_empty());
    assert_eq!(
        events_named(&events, "settings_changed").len(),
        settings_changed_before,
        "a refused operation read the settings"
    );

    let shown = printed_by(&stage, &["task", "show", TASK]);
    let feed = printed_by(&stage, &["feed"]);
    printed_by(&stage, &["review", "approve", TASK]);
    stage.events_with(1, "task_closed");

    assert_eq!(
        events_named(&stage.events(), "settings_changed").len(),
        settings_changed_before + 1
    );
    assert_eq!(
        refused_lines_of(&shown),
        [
            format!(
                "refused\treview.approve\tagent scripted\t2, last at {}",
                moment_of_the_last_refusal_of("review.approve", &events)
            ),
            format!(
                "refused\ttask.list\tagent scripted\t1, last at {}",
                moment_of_the_last_refusal_of("task.list", &events)
            ),
            format!(
                "refused\tevents.subscribe\tagent scripted\t1, last at {}",
                moment_of_the_last_refusal_of("events.subscribe", &events)
            ),
        ]
    );
    let refusals_in_the_feed: Vec<&str> = feed
        .lines()
        .filter(|line| line.contains(" operator_channel_refused "))
        .collect();
    assert_eq!(refusals_in_the_feed.len(), 4, "{feed}");
    assert!(
        refusals_in_the_feed[0].contains(" agent=\"scripted\" ")
            && refusals_in_the_feed[0].contains(" operation=\"review.approve\""),
        "{feed}"
    );
}

fn stage_with_descendants_left_behind() -> TaskStage {
    let stage = stage_with_the_agent("operator-channel", DESCENDANTS_LEFT_BEHIND);
    stage.stage.write_program("descendant", DESCENDANT);
    stage
}

fn close_the_task_and_wait_for_the_end_of_the_agent(stage: &TaskStage) {
    let events = stage.events_with_attention(1, "approval");
    let in_the_group_of_the_agent = pid_written_by(&stage.stage, "in-the-group-of-the-agent");
    assert_eq!(
        group_of(in_the_group_of_the_agent),
        group_of(pid_of_the_agent(&events))
    );
    printed_by(stage, &["review", "approve", TASK]);
    stage.events_with(1, "task_closed");
    wait_until("the group of the agent to end", || {
        !process_is_alive(in_the_group_of_the_agent)
    });
}

#[test]
fn descendants_left_behind_by_a_command_of_the_agent_are_refused_in_any_group() {
    let stage = stage_with_descendants_left_behind();
    create_the_task(&stage, STEP_FOR_THE_HUMAN);
    let events = stage.events_with_attention(1, "approval");
    let agent = pid_of_the_agent(&events);
    let parent = pid_written_by(&stage.stage, "parent");
    let in_the_group_of_the_agent = pid_written_by(&stage.stage, "in-the-group-of-the-agent");
    let in_its_own_group = pid_written_by(&stage.stage, "in-its-own-group");
    wait_until("the parent to end", || !process_is_alive(parent));
    assert_eq!(group_of(in_the_group_of_the_agent), group_of(agent));
    assert_ne!(group_of(in_its_own_group), group_of(agent));

    let_go(&stage.stage, "review");

    for call in [
        "in-the-group-of-the-agent-at-the-review",
        "in-its-own-group-at-the-review",
    ] {
        assert_eq!(
            OperatorCall::named(&stage.stage, call),
            OperatorCall::refused_because(AGENT_OF_THE_TASK),
            "{call}"
        );
    }
    let events = stage.events();
    assert_eq!(
        refusals_among(&events),
        [
            refusal_of_the_agent("review.approve"),
            refusal_of_the_agent("review.approve"),
        ]
    );
    assert!(events_named(&events, "step_approved").is_empty());
}

#[test]
fn descendant_that_outlived_its_agent_is_refused_as_a_process_of_the_closed_task() {
    let stage = stage_with_descendants_left_behind();
    create_the_task(&stage, STEP_FOR_THE_HUMAN);
    let_go(&stage.stage, "review");
    OperatorCall::named(&stage.stage, "in-its-own-group-at-the-review");
    close_the_task_and_wait_for_the_end_of_the_agent(&stage);

    let_go(&stage.stage, "end-of-the-task");

    assert_eq!(
        OperatorCall::named(&stage.stage, "in-its-own-group-at-the-end-of-the-task"),
        OperatorCall::refused_because(AGENT_OF_THE_TASK)
    );
    assert_eq!(
        refusals_among(&stage.events()).last(),
        Some(&json!(["review.approve", 1, null, null, SCRIPTED_AGENT]))
    );
}

#[test]
fn refusal_that_no_journal_takes_stays_a_refusal_and_arteld_prints_the_failure() {
    let mut stage = stage_with_descendants_left_behind();
    let config_without_the_project = stage.stage.shared_config();
    create_the_task(&stage, STEP_FOR_THE_HUMAN);
    let_go(&stage.stage, "review");
    OperatorCall::named(&stage.stage, "in-its-own-group-at-the-review");
    close_the_task_and_wait_for_the_end_of_the_agent(&stage);
    let_go(&stage.stage, "end-of-the-task");
    OperatorCall::named(&stage.stage, "in-its-own-group-at-the-end-of-the-task");
    write(
        &stage.stage.shared_config_file(),
        &config_without_the_project,
    );
    assert_eq!(printed_by(&stage, &["project", "list"]), "");
    let refusals_before = refusals_among(&stage.events()).len();

    let_go(&stage.stage, "end-of-the-project");
    let call = OperatorCall::named(&stage.stage, "in-its-own-group-at-the-end-of-the-project");
    let printed_by_arteld = stage.stop_daemon();

    assert_eq!(call, OperatorCall::refused_because(AGENT_OF_THE_TASK));
    assert_eq!(refusals_among(&stage.events()).len(), refusals_before);
    assert_eq!(
        printed_by_arteld,
        "arteld: the refusal of `review.approve` is not in the journal of project `web`: \
         project `web` is not registered\n"
    );
}

#[test]
fn every_command_of_the_project_is_refused_and_named_apart_from_the_agent() {
    let stage = stage_with_the_agent("single_turn", "");
    stage.write_project_config(EVERY_COMMAND_OF_THE_PROJECT);
    create_the_task(&stage, STEP_WITH_EVERY_COMMAND);

    stage.events_with_attention(1, "no_ready_signal");
    printed_by(&stage, &["task", "signal-ready", TASK]);
    stage.events_with(1, "task_closed");

    for call in ["setup", "condition", "count", "quick", "gate", "teardown"] {
        assert_eq!(
            OperatorCall::named(&stage.stage, call),
            OperatorCall::refused_because(COMMAND_OF_THE_TASK),
            "{call}"
        );
    }
    let refusals = refusals_among(&stage.events());
    let mut refusals_by_operation: BTreeMap<&str, usize> = BTreeMap::new();
    for refusal in &refusals {
        assert_eq!((&refusal[1], &refusal[4]), (&json!(1), &Value::Null));
        *refusals_by_operation
            .entry(refusal[0].as_str().unwrap())
            .or_default() += 1;
    }
    assert_eq!(
        refusals_by_operation,
        BTreeMap::from([
            ("project.list", 1),
            ("review.approve", 2),
            ("task.list", 1),
            ("task.show", 1),
            ("task.skip_step", 1),
            ("task.stop", 2),
        ])
    );
}

#[test]
fn same_operation_of_the_agent_and_of_a_command_of_the_project_is_shown_in_two_lines() {
    let stage = stage_with_the_agent(
        "operator-channel",
        "call-artel approval review approve web/1",
    );
    create_the_task(&stage, STEP_WITH_A_GATE_THAT_APPROVES);
    stage.events_with(1, "task_closed");

    let shown = printed_by(&stage, &["task", "show", TASK]);

    let events = stage.events();
    let [_, of_the_agent, of_the_gate] = events_named(&events, "operator_channel_refused")[..]
    else {
        panic!(
            "three operations are refused: {:#?}",
            refusals_among(&events)
        );
    };
    assert_eq!(
        refused_lines_of(&shown),
        [
            format!(
                "refused\treview.approve\ta command of the project\t2, last at {}",
                of_the_gate.occurrence.time
            ),
            format!(
                "refused\treview.approve\tagent scripted\t1, last at {}",
                of_the_agent.occurrence.time
            ),
        ]
    );
}

#[test]
fn readiness_check_is_refused_and_only_the_journal_of_its_project_tells_it() {
    let stage = stage_with_the_agent("single_turn", "");
    stage
        .stage
        .write_program("make", "call-artel gate task list");
    stage.commit_into_repository("Makefile", "test:\n\t@true\n");
    stage.write_project_config("[worktree]\nsetup = [\"call-artel setup project list\"]\n");
    printed_by(
        &stage,
        &["project", "add", "web", "web-repository", "--no-check"],
    );
    register_beside(&stage.stage, "api");

    artel(&stage, &["project", "check", "web"]);

    for call in ["setup", "gate"] {
        assert_eq!(
            OperatorCall::named(&stage.stage, call),
            OperatorCall::refused_because(
                "the readiness check of project `web` started this command"
            ),
            "{call}"
        );
    }
    let refusals = refusals_among(&stage.events());
    for operation in ["project.list", "task.list"] {
        assert!(
            refusals.contains(&json!([operation, null, null, null, null])),
            "{refusals:#?}"
        );
    }
    assert!(refusals_among(&stage.events_of("api")).is_empty());
}

#[test]
fn refusal_belongs_to_the_task_of_the_process_and_not_to_the_task_it_named() {
    let stage = TaskStage::with_agents(
        arteld(),
        &[(SCRIPTED_AGENT, "operator-channel"), ("neighbour", "hold")],
        &format!("implement = [{SCRIPTED_AGENT:?}]\nreview = [\"neighbour\"]"),
    );
    write_the_programs_of_the_caller(&stage.stage, &stage.stage);
    stage.stage.write_program(
        "commands-of-the-agent",
        "wait-for the-neighbour || exit 1\ncall-artel stop task stop web/2",
    );
    stage.write_workflow("neighbour", STEP_OF_THE_NEIGHBOUR);
    create_the_task(&stage, STEP_FOR_THE_HUMAN);
    printed_by(
        &stage,
        &["task", "create", "web", "neighbour", "Review the cursor"],
    );
    stage.events_when("the turn of the neighbour", |events| {
        events
            .iter()
            .any(|event| event.occurrence.task == Some(2) && name_of(event) == "turn_started")
    });

    let_go(&stage.stage, "the-neighbour");
    let call = OperatorCall::named(&stage.stage, "stop");

    assert_eq!(call, OperatorCall::refused_because(AGENT_OF_THE_TASK));
    let events = stage.events();
    assert_eq!(refusals_among(&events), [refusal_of_the_agent("task.stop")]);
    assert!(events_named(&events, "turn_stopped").is_empty());
    let own_task = printed_by(&stage, &["task", "show", "web/1"]);
    let named_task = printed_by(&stage, &["task", "show", "web/2"]);
    assert_eq!(refused_lines_of(&own_task).len(), 1, "{own_task}");
    assert!(refused_lines_of(&named_task).is_empty(), "{named_task}");
}

#[test]
fn agent_of_another_arteld_is_refused_by_its_name_in_the_journal_of_every_project() {
    let operated = DaemonStage::new(arteld());
    let _daemon = operated.start_daemon();
    register_beside(&operated, "api");
    register_beside(&operated, "web");
    let stage = stage_with_the_agent("operator-channel", "call-artel list task list");
    write_the_programs_of_the_caller(&stage.stage, &operated);

    create_the_task(&stage, STEP_FOR_THE_HUMAN);

    assert_eq!(
        OperatorCall::named(&stage.stage, "list"),
        OperatorCall::refused_because("agent `scripted` started this command")
    );
    for project in ["api", "web"] {
        assert_eq!(
            refusals_among(&operated.events_of(project)),
            [json!(["task.list", null, null, null, SCRIPTED_AGENT])],
            "{project}"
        );
    }
    assert!(refusals_among(&stage.events()).is_empty());
}

#[test]
fn process_of_a_task_is_refused_before_hello_and_a_broken_line_leaves_no_refusal() {
    let stage = TaskStage::with_one_agent(arteld(), "operator-channel");
    let hello = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "hello",
        "params": {"protocol_version": PROTOCOL_VERSION},
    });
    let list = |id: u64| json!({"jsonrpc": "2.0", "id": id, "method": "agent.list"});
    let answers_file = stage.root().join("answers.jsonl");
    stage
        .stage
        .write_program("send-lines", LINES_SENT_ONE_BY_ONE);
    stage.stage.write_program(
        "commands-of-the-agent",
        &format!(
            "send-lines '{}' 'not a request' '{}' '{hello}' '{}' > '{}' 2>&1",
            stage.stage.operator_socket().display(),
            list(1),
            list(3),
            answers_file.display(),
        ),
    );
    create_the_task(&stage, STEP_FOR_THE_HUMAN);
    stage.events_with_attention(1, "approval");

    let answers: Vec<Value> = fs::read_to_string(&answers_file)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|_| panic!("{line}")))
        .collect();

    let refusal = json!({
        "code": REFUSED,
        "message": format!("{AGENT_OF_THE_TASK}: only the human operates artel"),
    });
    assert_eq!(answers.len(), 4, "{answers:#?}");
    assert_eq!(answers[0]["error"]["code"], PARSE_ERROR);
    assert_eq!(answers[1]["error"], refusal);
    assert_eq!(
        answers[2]["result"],
        json!({"protocol_version": PROTOCOL_VERSION})
    );
    assert_eq!(answers[3]["error"], refusal);
    assert_eq!(
        refusals_among(&stage.events()),
        [
            refusal_of_the_agent("agent.list"),
            refusal_of_the_agent("agent.list"),
        ]
    );
}

#[test]
fn process_that_left_before_arteld_looked_at_it_is_refused() {
    let stage = DaemonStage::new(arteld());
    let daemon = stage.start_daemon();
    register_beside(&stage, "api");
    register_beside(&stage, "web");
    let list = json!({"jsonrpc": "2.0", "id": 1, "method": "task.list"});

    daemon.send(Signal::STOP);
    let sent = Command::new("perl")
        .args([
            "-MIO::Socket::UNIX",
            "-e",
            LINE_LEFT_WITHOUT_WAITING_FOR_THE_ANSWER,
        ])
        .arg(stage.operator_socket())
        .arg(list.to_string())
        .status()
        .unwrap();
    daemon.send(Signal::CONT);

    assert!(sent.success());
    for project in ["api", "web"] {
        wait_until("the refusal to reach the journal", || {
            !refusals_among(&stage.events_of(project)).is_empty()
        });
        assert_eq!(
            refusals_among(&stage.events_of(project)),
            [json!(["task.list", null, null, null, null])],
            "{project}"
        );
    }
}

#[test]
fn git_started_by_arteld_itself_is_refused_without_a_task() {
    let stage = stage_with_the_agent("single_turn", "");
    stage
        .stage
        .write_program("git", GIT_THAT_CALLS_ARTEL_FOR_THE_FIRST_CHECKPOINT);

    create_the_task(&stage, STEP_FOR_THE_HUMAN);

    assert_eq!(
        OperatorCall::named(&stage.stage, "git"),
        OperatorCall::refused_because("arteld started this command")
    );
    assert_eq!(
        refusals_among(&stage.events()),
        [json!(["review.approve", null, null, null, null])]
    );
}

#[test]
fn human_operates_artel_from_the_session_that_arteld_was_started_in() {
    let stage = stage_with_the_agent("hold", "");
    create_the_task(&stage, TWO_STEPS);
    stage.events_with(1, "turn_started");

    let paused = printed_by(&stage, &["task", "pause", TASK]);
    let steps = printed_by(&stage, &["task", "steps", TASK]);
    let resumed = printed_by(&stage, &["task", "resume", TASK]);
    let skipped = printed_by(&stage, &["task", "skip", TASK]);
    stage.events_with(1, "step_skipped");
    let shown = printed_by(&stage, &["task", "show", TASK]);

    assert_eq!(paused, "web/1\ton step plan, paused\tAdd the cursor\n");
    assert!(steps.contains("id = \"plan\""), "{steps}");
    assert_eq!(resumed, "web/1\ton step plan\tAdd the cursor\n");
    assert_eq!(skipped, "web/1\ton step plan\tAdd the cursor\n");
    assert!(refused_lines_of(&shown).is_empty(), "{shown}");
    assert!(refusals_among(&stage.events()).is_empty());
}
