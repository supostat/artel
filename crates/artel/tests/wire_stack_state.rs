#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::fs;
use std::path::PathBuf;

use artel_proto::{CheckKind, Event, EventKind};
use daemon_stage::{git, write};
use task_console::{
    TASK, answer, arteld, lines_of_the_branch_with_commits, number_of_the_last_attention,
    printed_by,
};
use task_stage::{PROJECT, SCRIPTED_AGENT, TaskStage, events_named};

const TWO_STEPS_THAT_CHANGE_THE_BASE: &str = r#"
[[step]]
id = "subscribers"
instruction = "Add the table of the subscribers."
gate = ["cat migrations/*.sql | diff - base.sql"]

[[step]]
id = "cursor"
instruction = "Give every subscriber a cursor."
gate = ["cat migrations/*.sql | diff - base.sql"]
"#;

const SETTINGS_OF_THE_PROJECT: &str = r#"
[worktree]
setup = ["cat migrations/*.sql > base.sql"]
snapshot = ["sh save-base.sh"]
restore = ["sh return-base.sh"]
"#;

const SAVE_THE_BASE: &str = r#"if test -f base.lock; then
    echo "the base is locked" >&2
    exit 3
fi
cp base.sql "$ARTEL_STACK_STATE/base.sql"
"#;

const RETURN_THE_BASE: &str = r#"if test -f base.lock; then
    echo "the base is locked" >&2
    exit 5
fi
cp "$ARTEL_STACK_STATE/base.sql" base.sql
"#;

const AT_THE_START_OF_THE_SECOND_STEP: &str = "create table feed;\ncreate table subscribers;\n";
const AFTER_THE_THIRD_TURN: &str = "create table feed;\ncreate table subscribers;\n\
    alter table subscribers add cursor;\ndrop table subscribers;\n";
const AT_THE_END_OF_THE_TASK: &str = "create table feed;\ncreate table subscribers;\n\
    alter table subscribers add cursor;\n";

#[derive(Debug, PartialEq, Eq)]
struct Work {
    last_commit: String,
    migrations: Vec<String>,
    uncommitted: String,
    base: String,
}

impl Work {
    fn before_the_third_turn_on(base: &str) -> Self {
        Self {
            last_commit: "Add the cursor".to_owned(),
            migrations: ["1.sql", "2.sql", "3.sql"].map(str::to_owned).to_vec(),
            uncommitted: "?? notes.txt".to_owned(),
            base: base.to_owned(),
        }
    }

    fn after_the_third_turn() -> Self {
        Self {
            last_commit: "Drop the subscribers".to_owned(),
            migrations: ["1.sql", "2.sql", "3.sql", "4.sql"]
                .map(str::to_owned)
                .to_vec(),
            uncommitted: String::new(),
            base: AFTER_THE_THIRD_TURN.to_owned(),
        }
    }

    fn in_the_copy_of(stage: &TaskStage) -> Self {
        let copy = stage.copy_directory();
        let mut migrations: Vec<String> = fs::read_dir(copy.join("migrations"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        migrations.sort();
        Self {
            last_commit: git(&copy, &["log", "--max-count=1", "--format=%s"]),
            migrations,
            uncommitted: git(&copy, &["status", "--porcelain"]),
            base: fs::read_to_string(copy.join("base.sql")).unwrap(),
        }
    }
}

fn stage_with_a_base() -> TaskStage {
    let stage = TaskStage::with_one_agent(arteld(), "stack-state");
    for (file, contents) in [
        (".gitignore", "base.*\n"),
        ("migrations/1.sql", "create table feed;\n"),
        ("save-base.sh", SAVE_THE_BASE),
        ("return-base.sh", RETURN_THE_BASE),
    ] {
        stage.commit_into_repository(file, contents);
    }
    stage
}

fn lock_of_the_base(stage: &TaskStage) -> PathBuf {
    stage.copy_directory().join("base.lock")
}

fn saved_states(stage: &TaskStage) -> PathBuf {
    stage
        .stage
        .data_directory()
        .join("projects")
        .join(PROJECT)
        .join("worktrees/.stack/1")
}

fn fate_of_the_stack(events: &[Event]) -> Vec<&'static str> {
    events
        .iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::CheckFinished {
                check: CheckKind::StackSnapshot,
                passed,
            } => Some(if passed { "saved" } else { "not saved" }),
            EventKind::CheckFinished {
                check: CheckKind::StackRestore,
                passed,
            } => Some(if passed { "returned" } else { "not returned" }),
            _ => None,
        })
        .collect()
}

fn wait_for_the_return_of_the_stack(stage: &TaskStage, count: usize) {
    stage.events_when(&format!("return of the stack number {count}"), |events| {
        fate_of_the_stack(events)
            .iter()
            .filter(|fate| **fate == "returned")
            .count()
            == count
    });
}

fn restore(stage: &TaskStage, point: [&str; 2]) -> (String, u64) {
    let [kind_of_the_point, number] = point;
    let reply = printed_by(stage, &["task", "restore", TASK, kind_of_the_point, number]);
    let number_of_the_restore = events_named(&stage.events_of_the_task(), "restore_requested")
        .last()
        .unwrap()
        .sequence_number;
    (reply, number_of_the_restore)
}

fn shown_stack(stage: &TaskStage) -> String {
    printed_by(stage, &["task", "show", TASK])
        .lines()
        .find_map(|line| line.strip_prefix("stack\t"))
        .unwrap()
        .to_owned()
}

#[test]
fn files_and_the_base_are_returned_together_through_failures_until_the_task_is_done() {
    let stage = stage_with_a_base();
    stage.write_project_config(SETTINGS_OF_THE_PROJECT);
    stage.write_workflow("feature", TWO_STEPS_THAT_CHANGE_THE_BASE);
    printed_by(
        &stage,
        &["project", "add", "web", "web-repository", "--no-check"],
    );
    let main_before_the_task = git(&stage.repository(), &["rev-parse", "main"]);

    printed_by(
        &stage,
        &["task", "create", "web", "feature", "Add the cursor"],
    );
    stage.events_with_attention(1, "no_ready_signal");
    assert_eq!(Work::in_the_copy_of(&stage), Work::after_the_third_turn());
    assert_eq!(shown_stack(&stage), "saved at the start of step cursor");

    let (reply, first_restore) = restore(&stage, ["--before-turn", "3"]);
    wait_for_the_return_of_the_stack(&stage, 1);
    assert_eq!(
        reply,
        format!(
            "restoring refs/checkpoints/1/3\tthe files as they are now will be kept at \
             refs/checkpoints/1/before-restore-{first_restore}\n\
             the stack goes back to its state at the start of step cursor\n\
             see how it goes with `artel task show web/1`\n"
        )
    );
    assert_eq!(
        Work::in_the_copy_of(&stage),
        Work::before_the_third_turn_on(AT_THE_START_OF_THE_SECOND_STEP)
    );

    restore(&stage, ["--before-restore", &first_restore.to_string()]);
    wait_for_the_return_of_the_stack(&stage, 2);
    assert_eq!(Work::in_the_copy_of(&stage), Work::after_the_third_turn());
    assert_eq!(
        shown_stack(&stage),
        format!("saved before restore {first_restore}")
    );

    write(&lock_of_the_base(&stage), "");
    restore(&stage, ["--before-turn", "3"]);
    let events = stage.events_with_attention(1, "restore_held");
    assert_eq!(Work::in_the_copy_of(&stage), Work::after_the_third_turn());
    assert_eq!(shown_stack(&stage), "restoring");
    answer(
        &stage,
        number_of_the_last_attention(&events, "restore_held"),
        "continue",
    );
    let events = stage.events_with_attention(1, "stack_restore_failed");
    let waiting_for_the_human = printed_by(&stage, &["attention", "list"]);
    assert!(
        waiting_for_the_human.contains("`sh return-base.sh` exited with code 5")
            && waiting_for_the_human.contains("\toutput\tthe base is locked\n"),
        "{waiting_for_the_human}"
    );
    assert_eq!(
        Work::in_the_copy_of(&stage),
        Work::before_the_third_turn_on(AFTER_THE_THIRD_TURN)
    );
    assert_eq!(shown_stack(&stage), "restoring");
    fs::remove_file(lock_of_the_base(&stage)).unwrap();
    answer(
        &stage,
        number_of_the_last_attention(&events, "stack_restore_failed"),
        "retry",
    );
    wait_for_the_return_of_the_stack(&stage, 3);
    assert_eq!(
        Work::in_the_copy_of(&stage),
        Work::before_the_third_turn_on(AT_THE_START_OF_THE_SECOND_STEP)
    );
    assert_eq!(shown_stack(&stage), "saved at the start of step cursor");
    assert!(saved_states(&stage).is_dir());

    printed_by(
        &stage,
        &[
            "session",
            "send",
            TASK,
            "Keep the subscribers and apply migration 3 again",
        ],
    );
    let events = stage.events_with(2, "copy_script_finished");

    assert!(!saved_states(&stage).exists());
    assert_eq!(
        Work::in_the_copy_of(&stage).base,
        AT_THE_END_OF_THE_TASK,
        "the base is made of the migrations"
    );
    assert_eq!(
        fate_of_the_stack(&events),
        [
            "saved",
            "saved",
            "saved",
            "returned",
            "saved",
            "returned",
            "not saved",
            "not returned",
            "returned",
        ]
    );
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 4);
    assert_eq!(printed_by(&stage, &["attention", "list"]), "");
    let gate = "cat migrations/*.sql | diff - base.sql";
    assert_eq!(
        printed_by(&stage, &["task", "show", TASK]),
        format!(
            "web/1\tAdd the cursor\n\
             workflow\tfeature\n\
             state\tdone\n\
             turns\t4\n\
             copy\t{}\tbranch task/1-add-the-cursor\tbase {main_before_the_task}\n\
             stack\tnot saved\n\
             {}\
             step\tsubscribers\tpassed\tauto\trole implement\tgate passed on attempt 1: {gate}\n\
             step\tcursor\tpassed\tauto\trole implement\tgate passed on attempt 1: {gate}\n",
            stage.copy_directory().display(),
            lines_of_the_branch_with_commits(
                &stage,
                &[
                    "Add the subscribers",
                    "Add the cursor",
                    "Describe the cursor"
                ]
            )
        )
    );
    assert_eq!(git(&stage.repository(), &["status", "--porcelain"]), "");
}
