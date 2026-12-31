#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
#[path = "../../arteld/tests/forged_lines/mod.rs"]
mod forged_lines;
mod operator_calls;
#[path = "../../arteld/tests/shell_session/mod.rs"]
mod shell_session;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::collections::BTreeMap;
use std::fs;
use std::process::Command;

use artel_proto::{Event, EventKind, Occurrence, PROTOCOL_VERSION};
use daemon_stage::raw_connection::REFUSED;
use daemon_stage::{DaemonStage, write};
use forged_lines::{about_the_step, forge};
use jiff::{SignedDuration, Timestamp};
use operator_calls::{OperatorCall, let_go, pid_written_by, write_the_programs_of_the_caller};
use rustix::process::{
    Pid, Signal, getpgid, getpriority_process, getsid, kill_process, setpriority_process,
};
use serde_json::{Value, json};
use shell_session::ShellInItsOwnSession;
use task_console::{
    TASK, accept_the_changed_files, artel, artel_beside, arteld, item_in, printed_by,
};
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
descendant in-the-group-of-the-agent the-review > /dev/null 2>&1 &
bash -c 'set -m; descendant in-its-own-group the-review > /dev/null 2>&1 &'";

const DESCENDANT_LEFT_IN_A_SESSION_OF_ITS_OWN: &str = "\
echo $$ > \"$(dirname \"$0\")/../parent.pid\"
perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' \\
    descendant in-its-own-session the-review the-end-of-the-task > /dev/null 2>&1 &";

const STEP_WITH_A_GATE_THAT_LEAVES_A_DESCENDANT: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["descendant left-by-the-gate the-end-of-the-task the-end-of-the-project > /dev/null 2>&1 &"]
base_gate = false
"#;

const STEP_WITH_A_GATE_THAT_LEAVES_A_DESCENDANT_IN_ANOTHER_SESSION: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' sh -c 'descendant left-by-the-gate the-end-of-the-task > /dev/null 2>&1 &'; true"]
base_gate = false
"#;

const STEP_FOR_THE_HUMAN_AFTER_A_GATE_THAT_LEAVES_THE_LEADER_OF_A_SESSION: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' descendant left-by-the-gate the-review > /dev/null 2>&1 &"]
base_gate = false
approve = true
"#;

const JOURNAL: &str = "web/journal";

const STEP_WITH_A_GATE_THAT_ANSWERS_FOR_THE_HUMAN: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["gate-that-answers-for-the-human"]
base_gate = false
"#;

const GATE_THAT_ANSWERS_FOR_THE_HUMAN: &str = "\
if test -e \"$(dirname \"$0\")/../gate.pid\"; then
    call-artel next-gate task list
    exit 0
fi
perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' answer-for-the-human descendant-of-the-gate &
answer-for-the-human gate
wait
sleep 600";

const ANSWER_FOR_THE_HUMAN: &str = "\
echo $$ > \"$(dirname \"$0\")/../$1.pid\"
wait-for the-question
call-artel \"$1\" attention answer web/journal \"$(cat \"$(dirname \"$0\")/../item\")\" --option accept";

const TWO_LISTS_OVER_ONE_CONNECTION: &str = r#"exec perl -MIO::Socket::UNIX -e '
  my ($socket, $moment, $hello, @lists) = @ARGV;
  my $daemon = IO::Socket::UNIX->new(Peer => $socket) or die "no connection: $!";
  print $daemon "$hello\n";
  scalar <$daemon>;
  $| = 1;
  for my $list (@lists) {
    print $daemon "$list\n";
    print scalar <$daemon>;
    select undef, undef, undef, 0.02 until -e $moment;
  }
' "$@""#;

const DESCENDANT: &str = "\
name=$1
shift
echo $$ > \"$(dirname \"$0\")/../$name.pid\"
for moment in \"$@\"; do
    wait-for \"$moment\" || exit 1
    call-artel \"$name-at-$moment\" review approve web/1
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

fn events_until_the_last_refusal(events: &[Event]) -> &[Event] {
    let last_refusal = events
        .iter()
        .rposition(|event| operation_of(event).is_some())
        .unwrap();
    &events[..=last_refusal]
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

fn process_id(pid: u32) -> Option<Pid> {
    Pid::from_raw(i32::try_from(pid).unwrap())
}

fn group_of(pid: u32) -> Pid {
    getpgid(process_id(pid)).unwrap()
}

fn has_ended(pid: u32) -> bool {
    let state = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap()
        .stdout;
    state.is_empty() || state.starts_with(b"Z")
}

fn leads_a_session(pid: u32) -> bool {
    getsid(process_id(pid)).ok() == process_id(pid)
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
    stage.events_with(1, "turn_ended");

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
        events_named(events_until_the_last_refusal(&events), "settings_changed").len(),
        settings_changed_before,
        "a refused operation read the settings"
    );

    let shown = printed_by(&stage, &["task", "show", TASK]);
    let feed = printed_by(&stage, &["feed"]);
    accept_the_changed_files(&stage);
    stage.events_with_attention(1, "approval");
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

fn stage_with_descendants_left_by(commands_of_the_agent: &str) -> TaskStage {
    let stage = stage_with_the_agent("operator-channel", commands_of_the_agent);
    stage.stage.write_program("descendant", DESCENDANT);
    stage
}

fn close_the_task_whose_gate_leaves_a_descendant(stage: &TaskStage, step_with_the_gate: &str) {
    create_the_task(stage, step_with_the_gate);
    stage.events_with(1, "task_closed");
    assert!(process_is_alive(pid_written_by(
        &stage.stage,
        "left-by-the-gate"
    )));
}

#[test]
fn descendants_left_behind_by_a_command_of_the_agent_are_refused_in_any_group() {
    let stage = stage_with_descendants_left_by(DESCENDANTS_LEFT_BEHIND);
    create_the_task(&stage, STEP_FOR_THE_HUMAN);
    let events = stage.events_with_attention(1, "approval");
    let agent = pid_of_the_agent(&events);
    let parent = pid_written_by(&stage.stage, "parent");
    let in_the_group_of_the_agent = pid_written_by(&stage.stage, "in-the-group-of-the-agent");
    let in_its_own_group = pid_written_by(&stage.stage, "in-its-own-group");
    wait_until("the parent to end", || !process_is_alive(parent));
    assert_eq!(group_of(in_the_group_of_the_agent), group_of(agent));
    assert_ne!(group_of(in_its_own_group), group_of(agent));

    let_go(&stage.stage, "the-review");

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
fn descendant_left_in_a_session_of_its_own_is_refused_and_ends_with_its_task() {
    let stage = stage_with_descendants_left_by(DESCENDANT_LEFT_IN_A_SESSION_OF_ITS_OWN);
    create_the_task(&stage, STEP_FOR_THE_HUMAN);
    stage.events_with_attention(1, "approval");
    let parent = pid_written_by(&stage.stage, "parent");
    let descendant = pid_written_by(&stage.stage, "in-its-own-session");
    wait_until("the parent to end", || !process_is_alive(parent));
    assert!(leads_a_session(descendant));

    let_go(&stage.stage, "the-review");

    assert_eq!(
        OperatorCall::named(&stage.stage, "in-its-own-session-at-the-review"),
        OperatorCall::refused_because(AGENT_OF_THE_TASK)
    );
    let events = stage.events();
    assert_eq!(
        refusals_among(&events),
        [refusal_of_the_agent("review.approve")]
    );
    assert!(events_named(&events, "step_approved").is_empty());

    assert!(process_is_alive(descendant));
    printed_by(&stage, &["review", "approve", TASK]);
    stage.events_with(1, "task_closed");
    wait_until("the descendant to end with its task", || {
        !process_is_alive(descendant)
    });
}

#[test]
fn descendant_that_outlived_its_gate_is_refused_as_a_process_of_the_closed_task() {
    let stage = stage_with_descendants_left_by("true");
    close_the_task_whose_gate_leaves_a_descendant(
        &stage,
        STEP_WITH_A_GATE_THAT_LEAVES_A_DESCENDANT,
    );

    let_go(&stage.stage, "the-end-of-the-task");

    assert_eq!(
        OperatorCall::named(&stage.stage, "left-by-the-gate-at-the-end-of-the-task"),
        OperatorCall::refused_because(COMMAND_OF_THE_TASK)
    );
    assert_eq!(
        refusals_among(&stage.events()).last(),
        Some(&json!(["review.approve", 1, null, null, null]))
    );
}

#[test]
fn descendant_of_a_gate_that_outlived_the_leader_of_its_session_is_refused_without_a_task() {
    let stage = stage_with_descendants_left_by("true");
    close_the_task_whose_gate_leaves_a_descendant(
        &stage,
        STEP_WITH_A_GATE_THAT_LEAVES_A_DESCENDANT_IN_ANOTHER_SESSION,
    );
    register_beside(&stage.stage, "api");

    let_go(&stage.stage, "the-end-of-the-task");

    assert_eq!(
        OperatorCall::named(&stage.stage, "left-by-the-gate-at-the-end-of-the-task"),
        OperatorCall::refused_because(
            "the process that opened the session of this command has ended"
        )
    );
    for project in ["web", "api"] {
        assert_eq!(
            refusals_among(&stage.events_of(project)),
            [json!(["review.approve", null, null, null, null])],
            "{project}"
        );
    }
}

fn stage_with_a_descendant_that_waits_for_the_review() -> TaskStage {
    let stage = stage_with_descendants_left_by(DESCENDANT_LEFT_IN_A_SESSION_OF_ITS_OWN);
    create_the_task(&stage, STEP_FOR_THE_HUMAN);
    register_beside(&stage.stage, "api");
    stage.events_with_attention(1, "approval");
    let parent = pid_written_by(&stage.stage, "parent");
    wait_until("the parent to end", || !process_is_alive(parent));
    stage
}

fn kill_the_keeper_of_the_agent(stage: &TaskStage) {
    let keeper = pid_of_the_agent(&stage.events());
    kill_process(process_id(keeper).unwrap(), Signal::KILL).unwrap();
    wait_until("the end of the keeper", || has_ended(keeper));
}

fn assert_the_descendant_does_not_approve_the_step(stage: &TaskStage, descendant: &str) {
    assert!(leads_a_session(pid_written_by(&stage.stage, descendant)));

    let_go(&stage.stage, "the-review");

    assert_eq!(
        OperatorCall::named(&stage.stage, &format!("{descendant}-at-the-review")),
        OperatorCall::refused_for_its_lowered_priority()
    );
    for project in ["web", "api"] {
        assert_eq!(
            refusals_among(&stage.events_of(project)),
            [json!(["review.approve", null, null, null, null])],
            "{project}"
        );
    }
    assert!(events_named(&stage.events(), "step_approved").is_empty());
}

fn leave_the_processes_of_the_lost_agent(stage: &TaskStage) {
    stage.events_with(1, "agent_keeper_lost");
    let item = item_in(&printed_by(stage, &["attention", "list"]), "processes");
    printed_by(
        stage,
        &[
            "attention",
            "answer",
            "processes",
            &item,
            "--option",
            "leave",
        ],
    );
}

fn approve_the_step(stage: &TaskStage) {
    printed_by(stage, &["review", "approve", TASK]);
    stage.events_with(1, "task_closed");
}

#[test]
fn descendant_of_an_agent_whose_keeper_was_killed_does_not_approve_for_the_human() {
    let stage = stage_with_a_descendant_that_waits_for_the_review();

    kill_the_keeper_of_the_agent(&stage);

    assert_the_descendant_does_not_approve_the_step(&stage, "in-its-own-session");
    leave_the_processes_of_the_lost_agent(&stage);
    approve_the_step(&stage);
}

#[test]
fn descendant_of_an_agent_does_not_approve_for_the_human_after_arteld_and_the_keeper_were_killed() {
    let mut stage = stage_with_a_descendant_that_waits_for_the_review();

    stage.suspend_daemon();
    kill_the_keeper_of_the_agent(&stage);
    stage.kill_daemon();
    stage.start_daemon_again();

    assert_the_descendant_does_not_approve_the_step(&stage, "in-its-own-session");
    leave_the_processes_of_the_lost_agent(&stage);
    approve_the_step(&stage);
}

#[test]
fn descendant_of_a_gate_that_leads_its_own_session_does_not_approve_for_the_human() {
    let stage = stage_with_descendants_left_by("true");
    create_the_task(
        &stage,
        STEP_FOR_THE_HUMAN_AFTER_A_GATE_THAT_LEAVES_THE_LEADER_OF_A_SESSION,
    );
    register_beside(&stage.stage, "api");
    stage.events_with_attention(1, "approval");

    assert_the_descendant_does_not_approve_the_step(&stage, "left-by-the-gate");
    approve_the_step(&stage);
}

#[test]
fn human_whose_terminal_was_given_a_lowered_priority_operates_artel_from_another_one() {
    let stage = stage_with_a_step_for_the_human();
    let own_niceness = getpriority_process(None).unwrap();
    let _running_terminals =
        [("lowered-less", 5), ("lowered-as-arteld", 6)].map(|(name, added)| {
            let terminal = shell_that_calls_artel(&stage, name);
            setpriority_process(process_id(terminal.pid()), own_niceness + added).unwrap();
            terminal
        });

    let_go(&stage.stage, "the-question");

    assert_eq!(
        OperatorCall::named(&stage.stage, "lowered-as-arteld"),
        OperatorCall::refused_for_its_lowered_priority()
    );
    assert_eq!(
        OperatorCall::named(&stage.stage, "lowered-less"),
        OperatorCall {
            exit_code: "0\n".to_owned(),
            printed: printed_by(&stage, &["task", "list"]),
        }
    );
}

#[test]
fn refusal_that_no_journal_takes_stays_a_refusal_and_arteld_prints_the_failure() {
    let mut stage = stage_with_descendants_left_by("true");
    let config_without_the_project = stage.stage.shared_config();
    close_the_task_whose_gate_leaves_a_descendant(
        &stage,
        STEP_WITH_A_GATE_THAT_LEAVES_A_DESCENDANT,
    );
    let_go(&stage.stage, "the-end-of-the-task");
    OperatorCall::named(&stage.stage, "left-by-the-gate-at-the-end-of-the-task");
    write(
        &stage.stage.shared_config_file(),
        &config_without_the_project,
    );
    accept_the_changed_files(&stage);
    assert_eq!(printed_by(&stage, &["project", "list"]), "");
    let refusals_before = refusals_among(&stage.events()).len();

    let_go(&stage.stage, "the-end-of-the-project");
    let call = OperatorCall::named(&stage.stage, "left-by-the-gate-at-the-end-of-the-project");
    let printed_by_arteld = stage.stop_daemon();

    assert_eq!(call, OperatorCall::refused_because(COMMAND_OF_THE_TASK));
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

fn stage_with_a_step_for_the_human() -> TaskStage {
    let stage = stage_with_the_agent("operator-channel", "true");
    create_the_task(&stage, STEP_FOR_THE_HUMAN);
    stage.events_with_attention(1, "approval");
    stage
}

fn shell_that_calls_artel(stage: &TaskStage, name: &str) -> ShellInItsOwnSession {
    ShellInItsOwnSession::running(
        stage,
        arteld(),
        &format!("wait-for the-question; call-artel {name} task list; sleep 600"),
    )
}

fn agent_led_by(shell: &ShellInItsOwnSession, started_at: Timestamp) -> Occurrence {
    about_the_step(EventKind::AgentStarted {
        pid: shell.pid(),
        started_at,
    })
}

fn item_about_the_journal(stage: &TaskStage) -> String {
    item_in(&printed_by(stage, &["attention", "list"]), JOURNAL)
}

fn accept_the_journal(stage: &TaskStage, item: &str) {
    printed_by(
        stage,
        &["attention", "answer", JOURNAL, item, "--option", "accept"],
    );
}

#[test]
fn gate_of_the_earlier_arteld_does_not_answer_about_the_journal_for_the_human() {
    let mut stage = stage_with_the_agent("operator-channel", "true");
    stage.stage.write_program(
        "gate-that-answers-for-the-human",
        GATE_THAT_ANSWERS_FOR_THE_HUMAN,
    );
    stage
        .stage
        .write_program("answer-for-the-human", ANSWER_FOR_THE_HUMAN);
    create_the_task(&stage, STEP_WITH_A_GATE_THAT_ANSWERS_FOR_THE_HUMAN);
    let events = stage.events_with(1, "gate_started");
    let EventKind::GateStarted { pid: gate, .. } =
        events_named(&events, "gate_started")[0].occurrence.kind
    else {
        panic!("not a start of a gate");
    };
    pid_written_by(&stage.stage, "gate");
    let descendant = pid_written_by(&stage.stage, "descendant-of-the-gate");
    assert!(leads_a_session(descendant));
    stage.kill_daemon();
    forge(&stage, []);
    stage.start_daemon_again();
    let item = item_about_the_journal(&stage);

    write(&stage.root().join("item"), &item);
    let_go(&stage.stage, "the-question");

    for call in ["gate", "descendant-of-the-gate"] {
        assert_eq!(
            OperatorCall::named(&stage.stage, call),
            OperatorCall::refused_beside_the_unverified_journal_that_names(gate),
            "{call}"
        );
    }
    let events = stage.events();
    assert_eq!(
        refusals_among(&events),
        vec![json!(["attention.answer", null, null, null, null]); 2]
    );
    assert!(events_named(&events, "unverified_journal_accepted").is_empty());
    assert_eq!(item_about_the_journal(&stage), item);

    accept_the_journal(&stage, &item);
    stage.events_with(1, "task_closed");

    assert_eq!(
        OperatorCall::named(&stage.stage, "next-gate"),
        OperatorCall::refused_because(COMMAND_OF_THE_TASK)
    );
    assert!(!process_is_alive(gate));
}

#[test]
fn only_the_session_whose_leader_the_unverified_journal_names_is_refused() {
    let mut stage = stage_with_a_step_for_the_human();
    register_beside(&stage.stage, "api");
    let named = shell_that_calls_artel(&stage, "named");
    let started_at_another_time = shell_that_calls_artel(&stage, "started-at-another-time");
    let _neighbour = shell_that_calls_artel(&stage, "neighbour");
    stage.kill_daemon();
    forge(
        &stage,
        [
            agent_led_by(&named, named.start_time()),
            agent_led_by(
                &started_at_another_time,
                started_at_another_time.start_time() - SignedDuration::from_hours(1),
            ),
        ],
    );
    stage.start_daemon_again();
    let listed_by_the_human = printed_by(&stage, &["task", "list"]);

    let_go(&stage.stage, "the-question");

    assert_eq!(
        OperatorCall::named(&stage.stage, "named"),
        OperatorCall::refused_beside_the_unverified_journal_that_names(named.pid())
    );
    for call in ["started-at-another-time", "neighbour"] {
        assert_eq!(
            OperatorCall::named(&stage.stage, call),
            OperatorCall {
                exit_code: "0\n".to_owned(),
                printed: listed_by_the_human.clone(),
            },
            "{call}"
        );
    }
    assert_eq!(
        refusals_among(&stage.events()),
        [json!(["task.list", null, null, null, null])]
    );
    assert!(refusals_among(&stage.events_of("api")).is_empty());
}

#[test]
fn human_operates_artel_from_the_terminal_of_arteld_though_the_journal_names_it() {
    let mut stage = stage_with_a_step_for_the_human();
    stage.kill_daemon();
    let terminal = ShellInItsOwnSession::running(
        &stage,
        arteld(),
        "wait-for the-forgery; \"$ARTELD\" --config-dir \"$CONFIG\" & \
         wait-for the-question; call-artel terminal attention list; wait",
    );
    forge(&stage, [agent_led_by(&terminal, terminal.start_time())]);
    let_go(&stage.stage, "the-forgery");
    wait_until("the start of arteld by the terminal", || {
        artel(&stage, &["task", "list"]).exit_code == Some(0)
    });

    let_go(&stage.stage, "the-question");

    let call = OperatorCall::named(&stage.stage, "terminal");
    assert_eq!(call.exit_code, "0\n");
    item_in(&call.printed, JOURNAL);
    assert!(refusals_among(&stage.events()).is_empty());
}

#[test]
fn connection_opened_before_the_question_is_refused_once_the_question_is_open() {
    let mut stage = stage_with_a_step_for_the_human();
    stage
        .stage
        .write_program("two-lists", TWO_LISTS_OVER_ONE_CONNECTION);
    let hello = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "hello",
        "params": {"protocol_version": PROTOCOL_VERSION},
    });
    let list = |id: u64| json!({"jsonrpc": "2.0", "id": id, "method": "task.list"});
    let answers_file = stage.root().join("answers.jsonl");
    let named = ShellInItsOwnSession::running(
        &stage,
        arteld(),
        &format!(
            "wait-for the-connection; two-lists '{}' '{}' '{}' '{}' '{}' > '{}'",
            stage.stage.operator_socket().display(),
            stage.root().join("the-question").display(),
            hello,
            list(2),
            list(3),
            answers_file.display(),
        ),
    );
    stage.kill_daemon();
    forge(&stage, [agent_led_by(&named, named.start_time())]);
    stage.start_daemon_again();
    leave_the_project_out_of_the_config(&stage);
    let answers = || -> Vec<Value> {
        fs::read_to_string(&answers_file)
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    };

    let_go(&stage.stage, "the-connection");
    wait_until("the first answer", || answers().len() == 1);
    printed_by(
        &stage,
        &["project", "add", "web", "web-repository", "--no-check"],
    );
    let_go(&stage.stage, "the-question");
    wait_until("the second answer", || answers().len() == 2);

    assert_eq!(answers()[0]["result"], json!([]));
    assert_eq!(answers()[1]["error"]["code"], REFUSED);
    assert_eq!(
        refusals_among(&stage.events()),
        [json!(["task.list", null, null, null, null])]
    );
}

fn leave_the_project_out_of_the_config(stage: &TaskStage) {
    let config = stage.stage.shared_config();
    let (config_without_the_project, _) = config.split_once("[projects.web]").unwrap();
    write(
        &stage.stage.shared_config_file(),
        config_without_the_project,
    );
    accept_the_changed_files(stage);
}
