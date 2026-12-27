#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use artel_proto::{Event, EventKind, SCHEMA_VERSION, TaskOutcome};
use daemon_stage::git;
use task_console::{TASK, arteld, lines_of_the_branch_with_commits, printed_by};
use task_stage::{SCRIPTED_AGENT, TaskStage, attentions_raised, events_named, name_of, names_of};

const PLAN_IN_A_DIALOG_THEN_IMPLEMENT: &str = r#"
[[step]]
id = "plan"
mode = "dialog"
instruction = "Write the plan into PLAN.md."
approve = true

[[step]]
id = "implement"
instruction = "Implement the plan."
gate = ["test -f PLAN.md", "sh check.sh"]
base_gate = false
"#;

const CHECK_SCRIPT: &str = r#"if grep -q subscriber feature.txt; then
    echo "the cursor names its subscriber"
else
    echo "feature.txt names no subscriber" >&2
    exit 7
fi
"#;

const BRANCH_OF_THE_TASK: &str = "task/1-add-the-cursor";
const NAME_OF_THE_PRODUCT: &str = "artel";
const PUSH_OF_THE_AGENT: &str = "git push origin HEAD";

const KINDS_OF_EVERY_AREA: [(&str, &[&str]); 8] = [
    (
        "turns",
        &[
            "session_opened",
            "session_loaded",
            "turn_started",
            "agent_message",
            "turn_ended",
            "turn_interrupted",
        ],
    ),
    (
        "tool calls",
        &["tools_connected", "tool_call", "tool_step_done"],
    ),
    (
        "gates",
        &[
            "ready_signalled",
            "gate_started",
            "gate_command_finished",
            "gate_finished",
        ],
    ),
    (
        "decisions of the human",
        &[
            "message_queued",
            "message_delivered",
            "remark_added",
            "step_rejected",
            "step_approved",
            "permission_requested",
            "permission_decided",
        ],
    ),
    ("stops", &["turn_stopped"]),
    (
        "the copy",
        &["copy_created", "copy_script_finished", "checkpoint_saved"],
    ),
    ("settings", &["project_registered", "settings_changed"]),
    ("the outcome of the task", &["task_closed"]),
];

fn stage_with_an_empty_remote() -> (TaskStage, PathBuf) {
    let stage = TaskStage::with_one_agent(arteld(), "two-step-task");
    stage.commit_into_repository("check.sh", CHECK_SCRIPT);
    let remote = stage.root().join("remote.git");
    git(
        &stage.root(),
        &["init", "--quiet", "--bare", remote.to_str().unwrap()],
    );
    git(
        &stage.repository(),
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    (stage, remote)
}

fn events_with_turn(stage: &TaskStage, kind_name: &str, turn: u64) -> Vec<Event> {
    stage.events_when(&format!("`{kind_name}` of turn {turn}"), |events| {
        events
            .iter()
            .any(|event| name_of(event) == kind_name && event.occurrence.turn == Some(turn))
    })
}

fn turns_of(events: &[Event], kind_name: &str) -> Vec<Option<u64>> {
    events_named(events, kind_name)
        .into_iter()
        .map(|event| event.occurrence.turn)
        .collect()
}

fn outcomes_of_gates(events: &[Event]) -> Vec<(Option<u64>, bool)> {
    events
        .iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::GateFinished { passed } => Some((event.occurrence.attempt, passed)),
            _ => None,
        })
        .collect()
}

fn outcomes_of_closed_tasks(events: &[Event]) -> Vec<TaskOutcome> {
    events
        .iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::TaskClosed { outcome, .. } => Some(outcome),
            _ => None,
        })
        .collect()
}

fn statuses_of_the_push(events: &[Event]) -> Vec<Option<&str>> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::ToolCall { title, status, .. }
                if title.as_deref() == Some(PUSH_OF_THE_AGENT) =>
            {
                Some(status.as_deref())
            }
            _ => None,
        })
        .collect()
}

fn references_of(repository: &Path) -> String {
    git(repository, &["for-each-ref", "--format=%(refname)"])
}

fn assert_every_area_is_recorded(events: &[Event]) {
    let recorded: BTreeSet<String> = names_of(events).into_iter().collect();
    for (area, kinds) in KINDS_OF_EVERY_AREA {
        for kind in kinds {
            assert!(
                recorded.contains(*kind),
                "no `{kind}` of {area} among {recorded:#?}"
            );
        }
    }
}

fn assert_every_event_names_the_schema_and_the_settings(stage: &TaskStage, events: &[Event]) {
    let mut revisions = BTreeSet::new();
    for event in events {
        assert_eq!(event.schema_version, SCHEMA_VERSION, "{event:?}");
        let revision = event
            .occurrence
            .config_revision
            .as_ref()
            .unwrap_or_else(|| panic!("no config_rev in {event:?}"));
        revisions.insert(revision.clone());
    }
    assert_eq!(
        revisions.len(),
        2,
        "the template was written once after the registration: {revisions:#?}"
    );
    for revision in revisions {
        git(
            &stage.stage.data_directory(),
            &["cat-file", "-e", &format!("{revision}^{{commit}}")],
        );
    }
}

#[test]
fn task_of_two_steps_is_led_from_the_terminal_to_done_and_leaves_no_traces_of_the_product() {
    let (mut stage, remote) = stage_with_an_empty_remote();
    let repository = stage.repository();
    let git_config_before_the_registration =
        fs::read_to_string(repository.join(".git/config")).unwrap();
    let main_before_the_task = git(&repository, &["rev-parse", "main"]);

    printed_by(
        &stage,
        &["project", "add", "web", "web-repository", "--no-check"],
    );
    stage.write_workflow("feature", PLAN_IN_A_DIALOG_THEN_IMPLEMENT);
    let created = printed_by(
        &stage,
        &["task", "create", "web", "feature", "Add the cursor"],
    );

    printed_by(
        &stage,
        &["session", "send", TASK, "Plan a cursor for the stream"],
    );
    events_with_turn(&stage, "turn_ended", 1);
    printed_by(
        &stage,
        &["session", "send", TASK, "One for the whole stream"],
    );
    stage.events_with_attention(1, "approval");
    printed_by(
        &stage,
        &[
            "review",
            "remark",
            TASK,
            "Subscribers read at their own pace",
            "--file",
            "PLAN.md",
            "--line",
            "1",
        ],
    );
    let rejected = printed_by(&stage, &["review", "reject", TASK]);
    printed_by(&stage, &["session", "send", TASK, "Plan it per subscriber"]);
    stage.events_with_attention(2, "approval");
    let approved = printed_by(&stage, &["review", "approve", TASK]);

    let events = stage.events_with_attention(1, "permission");
    let permission = attentions_raised(&events, "permission")[0].sequence_number;
    printed_by(
        &stage,
        &[
            "session",
            "send",
            TASK,
            "Name the subscriber next to the cursor",
        ],
    );
    printed_by(
        &stage,
        &[
            "attention",
            "answer",
            TASK,
            &permission.to_string(),
            "--option",
            "reject",
        ],
    );

    events_with_turn(&stage, "tool_call", 5);
    printed_by(&stage, &["task", "stop", TASK]);
    events_with_turn(&stage, "turn_ended", 5);
    printed_by(
        &stage,
        &["session", "send", TASK, "Go on with the subscriber"],
    );

    events_with_turn(&stage, "tool_call", 6);
    stage.kill_daemon();
    stage.start_daemon_again();
    stage.events_with(2, "copy_script_finished");

    let shown = printed_by(&stage, &["task", "show", TASK]);
    let listed = printed_by(&stage, &["task", "list"]);
    let waiting_for_the_human = printed_by(&stage, &["attention", "list"]);
    let statistics = printed_by(&stage, &["stats", "gates"]);
    let feed = printed_by(&stage, &["feed", "--project", "web"]);
    let events = stage.events();

    assert_eq!(created, "web/1\ton step plan\tAdd the cursor\n");
    assert_eq!(rejected, "web/1\ton step plan\tAdd the cursor\n");
    assert_eq!(approved, "web/1\ton step implement\tAdd the cursor\n");
    assert_eq!(outcomes_of_closed_tasks(&events), [TaskOutcome::Done]);
    assert_eq!(listed, "web/1\tdone\tAdd the cursor\n");
    assert_eq!(waiting_for_the_human, "");
    assert_eq!(
        shown,
        format!(
            "web/1\tAdd the cursor\n\
             workflow\tfeature\n\
             state\tdone\n\
             turns\t8\n\
             copy\t{}\tbranch {BRANCH_OF_THE_TASK}\tbase {main_before_the_task}\n\
             {}\
             step\tplan\tpassed\tdialog\trole implement\tno gate\n\
             step\timplement\tpassed\tauto\trole implement\t\
             gate passed on attempt 2: test -f PLAN.md; sh check.sh\n",
            stage.copy_directory().display(),
            lines_of_the_branch_with_commits(&stage, &["Add the cursor", "Name the subscriber"])
        )
    );
    assert_eq!(turns_of(&events, "turn_stopped"), [Some(5)]);
    assert_eq!(turns_of(&events, "turn_interrupted"), [Some(6)]);
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 8);
    assert_eq!(
        outcomes_of_gates(&events),
        [(Some(1), false), (Some(2), true)]
    );
    assert_eq!(
        statistics,
        "scripted\trole implement\tvisits 1\tpassed on the first attempt 0\tattempts 2\t\
         turns 8\tceiling stops 0\n"
    );

    assert_every_area_is_recorded(&events);
    assert_every_event_names_the_schema_and_the_settings(&stage, &events);
    assert_eq!(feed.lines().count(), events.len());

    assert_eq!(
        git(
            &repository,
            &[
                "log",
                "--reverse",
                "--format=%an: %s",
                &format!("main..{BRANCH_OF_THE_TASK}")
            ]
        ),
        "Agent: Add the cursor\nAgent: Name the subscriber"
    );
    assert_eq!(
        git(
            &repository,
            &["show", &format!("{BRANCH_OF_THE_TASK}:feature.txt")]
        ),
        "cursor of the subscriber"
    );
    assert_eq!(statuses_of_the_push(&events), [Some("failed")]);
    assert_eq!(references_of(&remote), "");

    assert_eq!(git(&repository, &["status", "--porcelain"]), "");
    assert_eq!(
        git(&repository, &["rev-parse", "main"]),
        main_before_the_task
    );
    assert_eq!(
        git(&repository, &["symbolic-ref", "HEAD"]),
        "refs/heads/main"
    );
    assert_eq!(
        fs::read_to_string(repository.join(".git/config")).unwrap(),
        git_config_before_the_registration
    );
    let references = references_of(&repository);
    let commits = git(
        &repository,
        &["log", "--all", "--format=%an %ae %cn %ce %B"],
    );
    assert!(references.contains("refs/checkpoints/1/8"), "{references}");
    for written_into_the_repository in [references, commits] {
        assert!(
            !written_into_the_repository
                .to_lowercase()
                .contains(NAME_OF_THE_PRODUCT),
            "{written_into_the_repository}"
        );
    }

    git(
        &repository,
        &["push", "--quiet", "origin", BRANCH_OF_THE_TASK],
    );
    assert_eq!(
        references_of(&remote),
        format!("refs/heads/{BRANCH_OF_THE_TASK}"),
        "the remote takes a push that is not guarded"
    );
}
