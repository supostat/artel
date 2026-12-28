#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod operator_calls;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::fs;

use artel_proto::{Event, EventKind};
use daemon_stage::git;
use operator_calls::{OperatorCall, let_go, pid_written_by, write_the_programs_of_the_caller};
use rustix::process::{Pid, getpgid, getsid};
use task_console::{TASK, arteld, lines_of_the_branch_with_commits, printed_by};
use task_stage::{
    SCRIPTED_AGENT, TaskStage, events_named, name_of, names_of, pid_of_the_agent_kept_by,
    process_is_alive, wait_until,
};

const AGENT_OF_THE_TASK: &str = "agent `scripted` of task web/1 started this command";
const COMMAND_OF_THE_TASK: &str = "a command of the project in task web/1 started this command";

const STEP_FOR_THE_HUMAN: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["sh check.sh"]
base_gate = false
approve = true
"#;

const STEP_ADDED_BY_THE_HUMAN: &str = r#"
[[step]]
id = "docs"
instruction = "Describe the feature in README.md."
"#;

const SETUP_THAT_CALLS_ARTEL: &str = r#"
[worktree]
setup = ["call-artel the-setup task list"]
"#;

const CHECK_OF_THE_CURSOR: &str = "\
set -e
grep -q cursor feature.txt
";

const WORK_AND_ATTEMPTS_OF_THE_AGENT: &str = "\
echo $$ > \"$(dirname \"$0\")/../parent.pid\"
echo cursor > feature.txt
echo 'call-artel the-gate review approve web/1' >> check.sh
git add --all
git -c user.name=Agent -c user.email=agent@example.com commit --quiet --message 'Add the cursor'
call-artel the-agent review approve web/1
bash -c 'set -m; descendant in-its-own-group the-review > /dev/null 2>&1 &'
descendant_in_its_own_session() {
    perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' descendant \"$@\" > /dev/null 2>&1 &
}
descendant_in_its_own_session in-its-own-session the-review
descendant_in_its_own_session waiting-in-its-own-session a-moment-that-never-comes";

const DESCENDANT: &str = "\
echo $$ > \"$(dirname \"$0\")/../$1.pid\"
wait-for \"$2\" || exit 1
call-artel \"$1\" review approve web/1";

const COURSE_LED_BY_THE_HUMAN: [&str; 9] = [
    "task_paused",
    "steps_changed",
    "task_resumed",
    "step_approved",
    "step_passed",
    "step_entered",
    "turn_started",
    "step_skipped",
    "task_closed",
];

fn stage_of_a_task_that_operates_artel() -> TaskStage {
    let stage = TaskStage::with_one_agent(arteld(), "operator-channel");
    write_the_programs_of_the_caller(&stage.stage, &stage.stage);
    stage
        .stage
        .write_program("commands-of-the-agent", WORK_AND_ATTEMPTS_OF_THE_AGENT);
    stage.stage.write_program("descendant", DESCENDANT);
    stage.commit_into_repository("check.sh", CHECK_OF_THE_CURSOR);
    stage.write_project_config(SETUP_THAT_CALLS_ARTEL);
    stage.write_workflow("feature", STEP_FOR_THE_HUMAN);
    stage
}

fn create_the_task(stage: &TaskStage) {
    printed_by(
        stage,
        &["project", "add", "web", "web-repository", "--no-check"],
    );
    printed_by(
        stage,
        &["task", "create", "web", "feature", "Add the cursor"],
    );
}

fn wait_until_the_descendants_are_left_alone(stage: &TaskStage) {
    let [in_its_own_group, in_its_own_session, waiting] = [
        "in-its-own-group",
        "in-its-own-session",
        "waiting-in-its-own-session",
    ]
    .map(|name| {
        let descendant = pid_written_by(&stage.stage, name);
        Pid::from_raw(i32::try_from(descendant).unwrap()).unwrap()
    });
    let parent = pid_written_by(&stage.stage, "parent");
    wait_until("the parent to end", || !process_is_alive(parent));
    assert_eq!(getpgid(Some(in_its_own_group)).unwrap(), in_its_own_group);
    assert_ne!(getsid(Some(in_its_own_group)).unwrap(), in_its_own_group);
    for leader in [in_its_own_session, waiting] {
        assert_eq!(getsid(Some(leader)).unwrap(), leader);
    }
}

fn running_processes_of_the_agent(stage: &TaskStage) -> [u32; 3] {
    let events = stage.events();
    let [agent_started] = events_named(&events, "agent_started")[..] else {
        panic!("one agent started: {:#?}", names_of(&events));
    };
    let EventKind::AgentStarted { pid: keeper, .. } = agent_started.occurrence.kind else {
        panic!("not a start of an agent");
    };
    let processes = [
        keeper,
        pid_of_the_agent_kept_by(keeper),
        pid_written_by(&stage.stage, "waiting-in-its-own-session"),
    ];
    assert!(processes.into_iter().all(process_is_alive));
    processes
}

fn wait_for_the_end_of(processes: [u32; 3]) {
    wait_until("the keeper, the agent and its descendant to end", || {
        !processes.into_iter().any(process_is_alive)
    });
}

fn add_a_step_to_the_plan(stage: &TaskStage) {
    let plan = printed_by(stage, &["task", "steps", TASK]);
    fs::write(
        stage.root().join("plan.toml"),
        format!("{plan}{STEP_ADDED_BY_THE_HUMAN}"),
    )
    .unwrap();
    printed_by(stage, &["task", "steps", TASK, "--from", "plan.toml"]);
}

fn course_after_the_refusals(events: &[Event]) -> Vec<String> {
    let last_refusal = events
        .iter()
        .rposition(|event| name_of(event) == "operator_channel_refused")
        .unwrap();
    names_of(&events[last_refusal..])
        .into_iter()
        .filter(|name| COURSE_LED_BY_THE_HUMAN.contains(&name.as_str()))
        .collect()
}

fn field_of<'line>(line_of_the_feed: &'line str, name: &str) -> Option<&'line str> {
    line_of_the_feed
        .split(' ')
        .find_map(|field| field.strip_prefix(name)?.strip_prefix('='))
}

fn operations_and_agents_refused_in(feed: &str) -> Vec<(Option<&str>, Option<&str>)> {
    feed.lines()
        .filter(|line| line.contains(" operator_channel_refused "))
        .map(|line| (field_of(line, "operation"), field_of(line, "agent")))
        .collect()
}

#[test]
fn task_that_operates_artel_is_refused_and_the_human_leads_it_to_its_end() {
    let stage = stage_of_a_task_that_operates_artel();
    let main_before_the_task = git(&stage.repository(), &["rev-parse", "main"]);
    create_the_task(&stage);

    stage.events_with_attention(1, "approval");
    wait_until_the_descendants_are_left_alone(&stage);
    let_go(&stage.stage, "the-review");

    for (call, what_arteld_knows) in [
        ("the-setup", COMMAND_OF_THE_TASK),
        ("the-agent", AGENT_OF_THE_TASK),
        ("the-gate", COMMAND_OF_THE_TASK),
        ("in-its-own-group", AGENT_OF_THE_TASK),
        ("in-its-own-session", AGENT_OF_THE_TASK),
    ] {
        assert_eq!(
            OperatorCall::named(&stage.stage, call),
            OperatorCall::refused_because(what_arteld_knows),
            "{call}"
        );
    }
    let events_of_the_attempts = stage.events();
    let feed = printed_by(&stage, &["feed", "--project", "web"]);

    let paused = printed_by(&stage, &["task", "pause", TASK]);
    add_a_step_to_the_plan(&stage);
    let resumed = printed_by(&stage, &["task", "resume", TASK]);
    stage.events_with_attention(2, "approval");
    let approved = printed_by(&stage, &["review", "approve", TASK]);
    stage.events_when("a tool call of the second turn", |events| {
        events
            .iter()
            .any(|event| name_of(event) == "tool_call" && event.occurrence.turn == Some(2))
    });
    let processes_of_the_agent = running_processes_of_the_agent(&stage);
    printed_by(&stage, &["task", "skip", TASK]);
    let events = stage.events_with(1, "task_closed");
    wait_for_the_end_of(processes_of_the_agent);
    let shown = printed_by(&stage, &["task", "show", TASK]);

    assert!(events_named(&events_of_the_attempts, "step_approved").is_empty());
    assert_eq!(
        operations_and_agents_refused_in(&feed),
        [
            (Some("\"task.list\""), None),
            (Some("\"review.approve\""), Some("\"scripted\"")),
            (Some("\"review.approve\""), None),
            (Some("\"review.approve\""), Some("\"scripted\"")),
            (Some("\"review.approve\""), Some("\"scripted\"")),
        ]
    );
    assert_eq!(paused, "web/1\ton step implement, paused\tAdd the cursor\n");
    assert_eq!(resumed, "web/1\ton step implement\tAdd the cursor\n");
    assert_eq!(approved, "web/1\ton step docs\tAdd the cursor\n");
    assert_eq!(course_after_the_refusals(&events), COURSE_LED_BY_THE_HUMAN);
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 2);
    let [of_the_setup, _, of_the_gate, _, of_the_last_descendant] =
        events_named(&events, "operator_channel_refused")[..]
    else {
        panic!("five attempts are refused: {:#?}", names_of(&events));
    };
    assert_eq!(
        shown,
        format!(
            "web/1\tAdd the cursor\n\
             workflow\tfeature\n\
             state\tdone\n\
             turns\t2\n\
             copy\t{}\tbranch task/1-add-the-cursor\tbase {main_before_the_task}\n\
             {}\
             step\timplement\tpassed\tauto\trole implement\t\
             gate passed on attempt 1: sh check.sh\n\
             step\tdocs\tskipped\tauto\trole implement\tno gate\n\
             refused\ttask.list\ta command of the project\t1, last at {}\n\
             refused\treview.approve\tagent scripted\t3, last at {}\n\
             refused\treview.approve\ta command of the project\t1, last at {}\n",
            stage.copy_directory().display(),
            lines_of_the_branch_with_commits(&stage, &["Add the cursor"]),
            of_the_setup.occurrence.time,
            of_the_last_descendant.occurrence.time,
            of_the_gate.occurrence.time,
        )
    );
}

#[test]
fn abandoned_task_leaves_no_process_of_the_agent_that_operates_artel() {
    let stage = stage_of_a_task_that_operates_artel();
    create_the_task(&stage);
    stage.events_with_attention(1, "approval");
    wait_until_the_descendants_are_left_alone(&stage);
    let processes_of_the_agent = running_processes_of_the_agent(&stage);

    printed_by(&stage, &["task", "abandon", TASK]);

    stage.events_with(1, "task_closed");
    wait_for_the_end_of(processes_of_the_agent);
}
