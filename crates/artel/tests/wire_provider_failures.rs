#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use artel_proto::{Event, EventKind};
use daemon_stage::git;
use task_console::{arteld, lines_of_the_branch_with_commits, printed_by};
use task_stage::{SCRIPTED_AGENT, TaskStage, attentions_raised, events_named};

const TWO_STEPS_WITH_A_GATE_ON_THE_FIRST: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["grep -q cursor feature.txt"]
base_gate = false

[[step]]
id = "document"
role = "implement"
instruction = "Document the feature."
"#;

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const FIRST_AGENT: &str = "first";
const SECOND_AGENT: &str = "second";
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
        panic!("attention `{reason}` was not raised once: {events:#?}");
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

#[test]
fn task_survives_a_signed_out_agent_and_two_outages_of_its_provider_and_is_done() {
    let stage = TaskStage::with_agents(
        arteld(),
        &[
            (FIRST_AGENT, "provider-failures"),
            (SECOND_AGENT, "step-done"),
        ],
        &format!("implement = [{FIRST_AGENT:?}, {SECOND_AGENT:?}]"),
    );
    stage.write_workflow("feature", TWO_STEPS_WITH_A_GATE_ON_THE_FIRST);
    register_the_project_and_create_the_task(&stage);

    let events = stage.events_with_attention(1, "sign_in_required");
    let signed_out = number_of_the_only_attention(&events, "sign_in_required");
    let waiting_for_the_human = printed_by(&stage, &["attention", "list"]);
    let answered = answer(&stage, signed_out, "retry");
    let events_in_the_pause = stage.events_with(2, "turn_interrupted");
    let waiting_in_the_pause = printed_by(&stage, &["attention", "list"]);
    stage.events_with(1, "provider_pause_ended");
    let events = stage.events_with(2, "copy_script_finished");

    let shown = printed_by(&stage, &["task", "show", TASK]);
    let feed = printed_by(&stage, &["feed", "--project", "web"]);

    assert_eq!(
        waiting_for_the_human,
        format!(
            "web/1\titem {signed_out}\tsign_in_required\tstep implement\t\
             Agent `first` is signed out of its account. Sign in with its own command line, \
             then give the step another turn, or abandon the task?\n\
             \toption retry\tGive the step another turn\n\
             \toption abandon\tAbandon the task\n\
             \toutput\tAuthentication required\n"
        )
    );
    assert_eq!(answered, TASK_ON_ITS_STEP);
    assert_eq!(waiting_in_the_pause, "");
    assert_eq!(events_named(&events, "attention_raised").len(), 1);

    let EventKind::TurnInterrupted {
        next_turn_at: Some(next_turn_at),
        ..
    } = events_named(&events_in_the_pause, "turn_interrupted")[1]
        .occurrence
        .kind
    else {
        panic!("no pause after the outage: {events_in_the_pause:#?}");
    };
    let started_turns = events_named(&events, "turn_started");
    let agents_of_turns: Vec<Option<&str>> = started_turns
        .iter()
        .map(|event| event.occurrence.agent.as_deref())
        .collect();
    assert_eq!(
        agents_of_turns,
        [
            Some(FIRST_AGENT),
            Some(FIRST_AGENT),
            Some(FIRST_AGENT),
            Some(FIRST_AGENT),
            Some(SECOND_AGENT),
        ]
    );
    assert!(started_turns[2].occurrence.time >= next_turn_at);
    assert_eq!(events_named(&events, "provider_pause_ended").len(), 1);

    assert_eq!(
        shown,
        format!(
            "web/1\tAdd the cursor\n\
             workflow\tfeature\n\
             state\tdone\n\
             turns\t5\n\
             copy\t{}\tbranch task/1-add-the-cursor\tbase {}\n\
             {}\
             step\timplement\tpassed\tauto\trole implement\t\
             gate passed on attempt 1: grep -q cursor feature.txt\n\
             step\tdocument\tpassed\tauto\trole implement\tno gate\n",
            stage.copy_directory().display(),
            git(&stage.repository(), &["rev-parse", "main"]),
            lines_of_the_branch_with_commits(&stage, &["Add the cursor"])
        )
    );

    let [
        signed_out_turn,
        turn_before_the_pause,
        turn_of_the_second_step,
    ] = feed_lines_of(&feed, "turn_interrupted")[..]
    else {
        panic!("three turns were interrupted:\n{feed}");
    };
    assert!(
        signed_out_turn.contains(" failure=\"sign_in_required\"")
            && !signed_out_turn.contains(" next_agent=")
            && !signed_out_turn.contains(" next_turn_at="),
        "{signed_out_turn}"
    );
    assert!(
        turn_before_the_pause.contains(" failure=\"provider_unavailable\"")
            && turn_before_the_pause.contains(&format!(" next_turn_at=\"{next_turn_at}\""))
            && !turn_before_the_pause.contains(" next_agent="),
        "{turn_before_the_pause}"
    );
    assert!(
        turn_of_the_second_step.contains(" failure=\"provider_unavailable\"")
            && turn_of_the_second_step.contains(" next_agent=\"second\"")
            && !turn_of_the_second_step.contains(" next_turn_at="),
        "{turn_of_the_second_step}"
    );
}

#[test]
fn outage_in_a_dialog_waits_in_the_queue_and_retry_gives_the_step_a_turn() {
    let stage = TaskStage::with_one_agent(arteld(), "provider-unavailable-once");
    stage.write_workflow("feature", ONE_STEP);
    register_the_project_and_create_the_task(&stage);
    stage.events_with(1, "turn_interrupted");

    printed_by(&stage, &["session", "set-mode", TASK, "dialog"]);
    let events = stage.events_with_attention(1, "provider_unavailable");
    let outage = number_of_the_only_attention(&events, "provider_unavailable");
    let began_at = events_named(&events, "turn_started")[0].occurrence.time;
    let waiting_for_the_human = printed_by(&stage, &["attention", "list"]);
    let answered = answer(&stage, outage, "retry");
    let events = stage.events_with(2, "turn_started");

    assert_eq!(
        waiting_for_the_human,
        format!(
            "web/1\titem {outage}\tprovider_unavailable\tstep implement\t\
             Agent `scripted` cannot reach its provider since {began_at:.0}. \
             Give the step a turn now or abandon the task?\n\
             \toption retry\tGive the step a turn now\n\
             \toption abandon\tAbandon the task\n\
             \toutput\tAPI Error: Connection refused: {{\n\
             \toutput\t  \"errorKind\": \"server_error\"\n\
             \toutput\t}}\n"
        )
    );
    assert_eq!(answered, TASK_ON_ITS_STEP);
    assert_eq!(
        events_named(&events, "turn_started")[1]
            .occurrence
            .agent
            .as_deref(),
        Some(SCRIPTED_AGENT)
    );
    assert_eq!(
        events_named(&events, "provider_pause_ended"),
        Vec::<&Event>::new()
    );
}
