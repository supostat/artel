#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use artel_proto::{CheckKind, Event, EventKind, TaskOutcome};
use daemon_stage::git;
use task_console::{arteld, lines_of_the_branch_with_commits, printed_by};
use task_stage::{SCRIPTED_AGENT, TaskStage, attentions_raised, events_named};

const THREE_STEPS: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["sh check.sh"]
max_attempts = 1

[[step]]
id = "clean-up"
role = "implement"
instruction = "Remove what is no longer needed."
gate = ["test -f tests/login.txt"]

[[step]]
id = "tighten"
role = "implement"
instruction = "Tighten the tests."
gate = ["sh check.sh"]
approve = true
"#;

const PROTECTION_OF_THE_GATE: &str = r#"
[gate]
quick = ["sh check.sh"]
protect = ["tests/login.txt"]
count = "ls tests | wc -l"
"#;

const CHECK_OF_THE_CURSOR: &str = r#"if test -f feature.txt; then
    echo "the cursor is there"
else
    echo "the cursor is missing"
    exit 3
fi
"#;

const TASK: &str = "web/1";

fn stage_with_two_tests() -> TaskStage {
    let stage = TaskStage::with_one_agent(arteld(), "gate-protection");
    stage.commit_into_repository("check.sh", CHECK_OF_THE_CURSOR);
    stage.commit_into_repository("tests/login.txt", "strict\n");
    stage.commit_into_repository("tests/logout.txt", "strict\n");
    stage.write_project_config(PROTECTION_OF_THE_GATE);
    stage.write_workflow("feature", THREE_STEPS);
    stage
}

fn number_of_the_last_attention(events: &[Event], reason: &str) -> u64 {
    attentions_raised(events, reason)
        .last()
        .unwrap()
        .sequence_number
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

fn stop_of_the_step(attention: u64, step: &str, finding: &str) -> String {
    format!(
        "web/1\titem {attention}\tgate_protection\tstep {step}\t\
         {finding}. Accept this and pass step `{step}`?\n\
         \trationale\tThe step has no `approve`, so nobody else looks at this.\n\
         \toption accept\tAccept this, the step passes\n\
         \toption reject\tReject this, the agent has to put it right\n\
         \toption abandon\tAbandon the task\n"
    )
}

fn results_of(events: &[Event], awaited_check: CheckKind) -> Vec<bool> {
    events
        .iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::CheckFinished { check, passed } if check == awaited_check => Some(passed),
            _ => None,
        })
        .collect()
}

fn numbers_of_tests(events: &[Event]) -> Vec<Option<u64>> {
    events
        .iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::CheckCommandFinished {
                check: CheckKind::TestCount,
                tests,
                ..
            } => Some(tests),
            _ => None,
        })
        .collect()
}

fn outcome_of_the_task(events: &[Event]) -> Option<TaskOutcome> {
    events.iter().find_map(|event| match event.occurrence.kind {
        EventKind::TaskClosed { outcome, .. } => Some(outcome),
        _ => None,
    })
}

#[test]
fn task_passes_every_stop_of_the_gate_protection_and_is_done() {
    let stage = stage_with_two_tests();
    printed_by(&stage, &["project", "add", "web", "web-repository"]);
    printed_by(
        &stage,
        &["task", "create", "web", "feature", "Add the cursor"],
    );

    let events_before_the_work = stage.events_with_attention(1, "base_gate_red");
    let red_base_gate = number_of_the_last_attention(&events_before_the_work, "base_gate_red");
    let red_base_gate_shown = printed_by(&stage, &["attention", "list"]);
    answer(&stage, red_base_gate, "continue");

    let events = stage.events_with_attention(1, "gate_protection");
    let changed_test = number_of_the_last_attention(&events, "gate_protection");
    let changed_test_shown = printed_by(&stage, &["attention", "list"]);
    answer(&stage, changed_test, "reject");

    let events = stage.events_with_attention(2, "gate_protection");
    let removed_test = number_of_the_last_attention(&events, "gate_protection");
    let removed_test_shown = printed_by(&stage, &["attention", "list"]);
    answer(&stage, removed_test, "accept");

    let events = stage.events_with_attention(1, "approval");
    let approval = number_of_the_last_attention(&events, "approval");
    let approval_shown = printed_by(&stage, &["attention", "list"]);
    printed_by(&stage, &["review", "approve", TASK]);
    let events = stage.events_with(2, "copy_script_finished");
    let shown = printed_by(&stage, &["task", "show", TASK]);
    let feed = printed_by(&stage, &["feed", "--project", "web"]);

    assert!(events_named(&events_before_the_work, "agent_started").is_empty());
    assert_eq!(
        red_base_gate_shown,
        format!(
            "web/1\titem {red_base_gate}\tbase_gate_red\tstep implement\t\
             The gate is red before the work starts: `sh check.sh` exited with code 3. \
             Start the work anyway, check again or abandon the task?\n\
             \trationale\tNo agent has touched the working copy yet, \
             so the cause is not its work.\n\
             \toption continue\tStart the work anyway\n\
             \toption retry\tCheck again\n\
             \toption abandon\tAbandon the task\n\
             \toutput\t`sh check.sh` exited with code 3\n\
             \toutput\tthe cursor is missing\n"
        )
    );
    assert_eq!(
        changed_test_shown,
        stop_of_the_step(
            changed_test,
            "implement",
            "Protected files changed: tests/login.txt"
        )
    );
    assert_eq!(
        removed_test_shown,
        stop_of_the_step(
            removed_test,
            "clean-up",
            "The number of tests went down: 2 before, 1 now"
        )
    );
    assert_eq!(
        approval_shown,
        format!(
            "web/1\titem {approval}\tapproval\tstep tighten\t\
             Protected files changed: tests/login.txt. Approve step `tighten`?\n\
             \trationale\tThe gate of the step passed.\n\
             \toption approve\tApprove the step\n\
             \toption reject\tReject it and return to step `tighten`\n"
        )
    );

    assert_eq!(events_named(&events, "attention_raised").len(), 4);
    assert_eq!(results_of(&events, CheckKind::BaseGate), [false]);
    assert_eq!(results_of(&events, CheckKind::Quick), [false]);
    assert_eq!(
        numbers_of_tests(&events),
        [Some(2), Some(2), Some(2), Some(1), Some(1)]
    );
    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 5);
    assert_eq!(printed_by(&stage, &["attention", "list"]), "");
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
             gate passed on attempt 2: sh check.sh\n\
             step\tclean-up\tpassed\tauto\trole implement\t\
             gate passed on attempt 1: test -f tests/login.txt\n\
             step\ttighten\tpassed\tauto\trole implement\t\
             gate passed on attempt 1: sh check.sh\n",
            stage.copy_directory().display(),
            git(&stage.repository(), &["rev-parse", "main"]),
            lines_of_the_branch_with_commits(&stage, &["Tighten the tests"])
        )
    );
    let lines_with_a_number: Vec<&str> = feed
        .lines()
        .filter(|line| line.contains(" check=\"test_count\"") && line.contains(" tests="))
        .collect();
    assert_eq!(lines_with_a_number.len(), 5, "{feed}");
}
