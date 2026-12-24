#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use artel_proto::{Event, EventKind, TaskOutcome};
use daemon_stage::git;
use task_console::{arteld, lines_of_the_branch_with_commits, printed_by};
use task_stage::{SCRIPTED_AGENT, TaskStage, attentions_raised, events_named};

const STEP_WITH_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["sh check.sh"]
base_gate = false
"#;

const STEP_WITHOUT_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const CHECK_THAT_HANGS_WITHOUT_A_SUBSCRIBER: &str = r#"if grep -q subscriber feature.txt; then
    echo "the cursor names its subscriber"
else
    echo "waiting for the subscriber"
    sleep 300
fi
"#;

const TASK: &str = "web/1";
const TASK_ON_ITS_STEP: &str = "web/1\ton step implement\tAdd the cursor\n";

fn register_the_project_and_create_the_task(stage: &TaskStage) {
    printed_by(stage, &["project", "add", "web", "web-repository"]);
    let created = printed_by(
        stage,
        &["task", "create", "web", "feature", "Add the cursor"],
    );
    assert_eq!(created, TASK_ON_ITS_STEP);
}

fn number_of_the_only_attention(events: &[Event], reason: &str) -> u64 {
    let [raised] = attentions_raised(events, reason)[..] else {
        panic!("attention `{reason}` was raised more than once: {events:#?}");
    };
    raised.sequence_number
}

fn answer(stage: &TaskStage, attention: u64, option: &str) -> String {
    printed_by(
        stage,
        &[
            "attention",
            "answer",
            TASK,
            &attention.to_string(),
            "--option",
            option,
        ],
    )
}

fn feed_lines_of<'feed>(feed: &'feed str, kind_name: &str) -> Vec<&'feed str> {
    feed.lines()
        .filter(|line| line.split(' ').nth(2) == Some(kind_name))
        .collect()
}

fn turns_of(events: &[Event], kind_name: &str) -> Vec<Option<u64>> {
    events_named(events, kind_name)
        .into_iter()
        .map(|event| event.occurrence.turn)
        .collect()
}

fn outcome_of_the_task(events: &[Event]) -> Option<TaskOutcome> {
    events.iter().find_map(|event| match event.occurrence.kind {
        EventKind::TaskClosed { outcome, .. } => Some(outcome),
        _ => None,
    })
}

#[test]
fn task_survives_a_crash_a_hanging_turn_and_a_hanging_gate_and_is_done() {
    let stage = TaskStage::with_one_agent(arteld(), "agent-failures");
    stage.commit_into_repository("check.sh", CHECK_THAT_HANGS_WITHOUT_A_SUBSCRIBER);
    stage.write_workflow("feature", STEP_WITH_A_GATE);
    stage.write_project_config("turn_timeout = \"5s\"\n\n[gate]\ntimeout = \"2s\"\n");
    register_the_project_and_create_the_task(&stage);

    let events = stage.events_with_attention(1, "turn_timed_out");
    let timed_out_turn = number_of_the_only_attention(&events, "turn_timed_out");
    let waiting_for_the_human = printed_by(&stage, &["attention", "list"]);
    let answered = answer(&stage, timed_out_turn, "retry");
    stage.events_with(2, "copy_script_finished");

    let events = stage.events_of_the_task();
    let shown = printed_by(&stage, &["task", "show", TASK]);
    let listed = printed_by(&stage, &["task", "list"]);
    let feed = printed_by(&stage, &["feed", "--project", "web"]);

    assert_eq!(
        waiting_for_the_human,
        format!(
            "web/1\titem {timed_out_turn}\tturn_timed_out\tstep implement\t\
             The turn of the agent was stopped because it ran longer than its time limit. \
             Give the step another turn or abandon the task?\n\
             \toption retry\tGive the step another turn\n\
             \toption abandon\tAbandon the task\n"
        )
    );
    assert_eq!(answered, TASK_ON_ITS_STEP);
    assert_eq!(turns_of(&events, "turn_interrupted"), [Some(1)]);
    assert_eq!(turns_of(&events, "turn_timed_out"), [Some(2)]);
    assert_eq!(events_named(&events, "attention_raised").len(), 1);
    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
    assert_eq!(listed, "web/1\tdone\tAdd the cursor\n");
    assert_eq!(printed_by(&stage, &["attention", "list"]), "");
    assert_eq!(
        shown,
        format!(
            "web/1\tAdd the cursor\n\
             workflow\tfeature\n\
             state\tdone\n\
             turns\t4\n\
             copy\t{}\tbranch task/1-add-the-cursor\tbase {}\n\
             {}\
             step\timplement\tpassed\tauto\trole implement\t\
             gate passed on attempt 2: sh check.sh\n",
            stage.copy_directory().display(),
            git(&stage.repository(), &["rev-parse", "main"]),
            lines_of_the_branch_with_commits(&stage, &["Add the cursor", "Name the subscriber"])
        )
    );
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 4);

    assert_eq!(feed_lines_of(&feed, "turn_interrupted").len(), 1);
    assert_eq!(feed_lines_of(&feed, "turn_timed_out").len(), 1);
    let [stopped_command, finished_command] = feed_lines_of(&feed, "gate_command_finished")[..]
    else {
        panic!("the gate ran twice:\n{feed}");
    };
    assert!(
        stopped_command.contains(" timed_out=true") && !stopped_command.contains(" exit_code="),
        "{stopped_command}"
    );
    assert!(
        finished_command.contains(" exit_code=0") && !finished_command.contains(" timed_out="),
        "{finished_command}"
    );
}

#[test]
fn turns_that_keep_failing_wait_for_the_human_and_a_hanging_teardown_is_marked_in_the_feed() {
    let stage = TaskStage::with_one_agent(arteld(), "crash-three-times");
    stage.write_workflow("feature", STEP_WITHOUT_A_GATE);
    stage.write_project_config("[worktree]\ntimeout = \"1s\"\nteardown = [\"sleep 300\"]\n");
    register_the_project_and_create_the_task(&stage);

    let events = stage.events_with_attention(1, "turns_keep_failing");
    let failing_turns = number_of_the_only_attention(&events, "turns_keep_failing");
    let waiting_for_the_human = printed_by(&stage, &["attention", "list"]);
    let abandoned = answer(&stage, failing_turns, "abandon");
    stage.events_with(2, "copy_script_finished");
    let feed = printed_by(&stage, &["feed", "--project", "web"]);

    assert_eq!(
        waiting_for_the_human,
        format!(
            "web/1\titem {failing_turns}\tturns_keep_failing\tstep implement\t\
             The turns of the agent keep failing: 3 in a row. \
             Give the step another turn or abandon the task?\n\
             \toption retry\tGive the step another turn\n\
             \toption abandon\tAbandon the task\n\
             \toutput\tthe agent closed the connection\n"
        )
    );
    assert_eq!(abandoned, "web/1\tabandoned\tAdd the cursor\n");
    assert_eq!(feed_lines_of(&feed, "turn_interrupted").len(), 3);
    let [setup, teardown] = feed_lines_of(&feed, "copy_script_finished")[..] else {
        panic!("the copy was prepared and folded once:\n{feed}");
    };
    assert!(!setup.contains(" timed_out="), "{setup}");
    assert!(
        teardown.contains(" script=\"teardown\"") && teardown.contains(" timed_out=true"),
        "{teardown}"
    );
}
