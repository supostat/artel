#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::fs;
use std::path::PathBuf;

use artel_proto::{Event, EventKind};
use daemon_stage::git;
use task_console::{artel, arteld, printed_by};
use task_stage::{PROJECT, SCRIPTED_AGENT, TaskStage, events_named, wait_until};

const BRANCH: &str = "task/1-add-the-cursor";

const FEATURE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["test -f feature.txt"]
base_gate = false
"#;

const REWORK: &str = r#"
[[step]]
id = "rework"
role = "implement"
instruction = "Work the remarks off."
gate = ["grep cursor notes.txt"]
"#;

fn directory_of_the_copy_of(stage: &TaskStage, task: u64) -> PathBuf {
    stage
        .stage
        .data_directory()
        .join("projects")
        .join(PROJECT)
        .join("worktrees")
        .join(format!("{PROJECT}-{task}"))
}

fn commit_named(stage: &TaskStage, revision: &str) -> String {
    git(&stage.repository(), &["rev-parse", revision])
}

fn file_of_the_branch(stage: &TaskStage, file: &str) -> String {
    git(&stage.repository(), &["show", &format!("{BRANCH}:{file}")])
}

fn number_of_the_creation_of(events: &[Event], task: u64) -> u64 {
    events_named(events, "task_created")
        .into_iter()
        .find(|event| event.occurrence.task == Some(task))
        .expect("the task was created")
        .sequence_number
}

fn base_of_the_copy_of(events: &[Event], task: u64) -> String {
    events_named(events, "copy_created")
        .into_iter()
        .filter(|event| event.occurrence.task == Some(task))
        .find_map(|event| match &event.occurrence.kind {
            EventKind::CopyCreated { base, .. } => Some(base.clone()),
            _ => None,
        })
        .expect("the copy was created")
}

fn refused(stage: &TaskStage, arguments: &[&str]) -> String {
    let printed = artel(stage, arguments);
    assert_eq!(
        (printed.exit_code, printed.output.as_str()),
        (Some(1), ""),
        "artel {arguments:?} was not refused"
    );
    printed.errors
}

#[test]
fn closed_task_goes_on_twice_and_ends_as_one_branch_on_top_of_main() {
    let stage = TaskStage::with_one_agent(arteld(), "task-reopen");
    stage.write_workflow("feature", FEATURE);
    stage.write_workflow("rework", REWORK);
    printed_by(
        &stage,
        &["project", "add", "web", "web-repository", "--no-check"],
    );

    printed_by(
        &stage,
        &["task", "create", "web", "feature", "Add the cursor"],
    );
    stage.events_with(2, "copy_script_finished");
    stage.commit_into_repository("feed.txt", "feed\n");
    let main_commit = commit_named(&stage, "main");
    let tip_of_the_first = commit_named(&stage, BRANCH);
    printed_by(
        &stage,
        &[
            "review",
            "remark",
            "web/1",
            "Name the cursor",
            "--file",
            "feature.txt",
            "--line",
            "1",
        ],
    );
    printed_by(&stage, &["review", "remark", "web/1", "Mention the cursor"]);

    let second = printed_by(&stage, &["task", "reopen", "web/1"]);
    let second_copy = directory_of_the_copy_of(&stage, 2);
    wait_until("the uncommitted file of the second task", || {
        fs::read_to_string(second_copy.join("notes.txt"))
            .is_ok_and(|contents| contents == "half of the notes\n")
    });
    let tip_of_the_second = commit_named(&stage, BRANCH);
    printed_by(&stage, &["task", "abandon", "web/2"]);
    let events_of_two_tasks = stage.events_with(4, "copy_script_finished");
    printed_by(&stage, &["review", "remark", "web/2", "Finish the notes"]);
    let refusal_for_the_first = refused(&stage, &["task", "reopen", "web/1"]);
    let refusal_of_a_late_remark = refused(&stage, &["review", "remark", "web/1", "Too late"]);
    let refusal_of_a_new_task_on_the_branch = refused(
        &stage,
        &[
            "task", "create", "web", "feature", "Anew", "--branch", BRANCH,
        ],
    );

    let third = printed_by(&stage, &["task", "reopen", "web/2", "--workflow", "rework"]);
    let events = stage.events_with(6, "copy_script_finished");
    let shown_second = printed_by(&stage, &["task", "show", "web/2"]);
    let shown_third = printed_by(&stage, &["task", "show", "web/3"]);

    assert_eq!(
        second,
        "web/2\ton step implement\tAdd the cursor\tcontinues web/1\n"
    );
    assert_eq!(
        third,
        "web/3\ton step rework\tAdd the cursor\tcontinues web/2\n"
    );
    assert_eq!(
        refusal_for_the_first,
        "artel: arteld refused: task web/1 is continued by task web/2: go on with that one\n"
    );
    assert_eq!(refusal_of_a_late_remark, refusal_for_the_first);
    assert_eq!(
        refusal_of_a_new_task_on_the_branch,
        format!(
            "artel: arteld refused: the last task on branch {BRANCH}, web/2, was abandoned, \
             its changes were never accepted: reopen task web/2, a task created anew would take \
             them for accepted ones\n"
        )
    );

    assert_eq!(
        base_of_the_copy_of(&events_of_two_tasks, 2),
        tip_of_the_first
    );
    assert_eq!(base_of_the_copy_of(&events, 3), tip_of_the_second);
    assert!(
        shown_second.starts_with(
            "web/2\tAdd the cursor\n\
             workflow\tfeature\n\
             state\tabandoned\n\
             continues\tweb/1\n\
             continued by\tweb/3\n\
             turns\t1\n"
        ),
        "{shown_second}"
    );
    assert_eq!(
        shown_third,
        format!(
            "web/3\tAdd the cursor\n\
             workflow\trework\n\
             state\tdone\n\
             continues\tweb/2\n\
             uncommitted changes\tcarried over from refs/checkpoints/2/before-reopening-{}\n\
             turns\t1\n\
             copy\t{}\tbranch {BRANCH}\tbase {tip_of_the_second}\n\
             branch\t{BRANCH}\tcommits 3\t2 made before the task\n\
             commit\t{}\tAgent\tDraft the cursor\tmade before the task\n\
             commit\t{}\tAgent\tName the cursor\tmade before the task\n\
             commit\t{}\tAgent\tFinish the notes\n\
             step\trework\tpassed\tauto\trole implement\t\
             gate passed on attempt 1: grep cursor notes.txt\n",
            number_of_the_creation_of(&events, 3),
            directory_of_the_copy_of(&stage, 3).display(),
            commit_named(&stage, &format!("{BRANCH}~2")),
            commit_named(&stage, &format!("{BRANCH}~1")),
            commit_named(&stage, BRANCH),
        )
    );
    assert_eq!(
        printed_by(&stage, &["task", "list"]),
        "web/1\tdone\tAdd the cursor\n\
         web/2\tabandoned\tAdd the cursor\tcontinues web/1\n\
         web/3\tdone\tAdd the cursor\tcontinues web/2\n"
    );
    assert_eq!(
        printed_by(&stage, &["worktree", "list", "web"]),
        format!(
            "web/3\t{}\tbranch {BRANCH}\tclean\ttask done\n",
            directory_of_the_copy_of(&stage, 3).display()
        )
    );

    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 3);
    assert_eq!(printed_by(&stage, &["attention", "list"]), "");
    assert_eq!(commit_named(&stage, &format!("{BRANCH}~3")), main_commit);
    assert_eq!(commit_named(&stage, "main"), main_commit);
    assert_eq!(file_of_the_branch(&stage, "feature.txt"), "cursor");
    assert_eq!(
        file_of_the_branch(&stage, "notes.txt"),
        "notes of the cursor"
    );
    assert_eq!(
        git(
            &stage.repository(),
            &["for-each-ref", "--format=%(refname:short)", "refs/heads"]
        ),
        format!("main\n{BRANCH}")
    );
    assert_eq!(git(&stage.repository(), &["status", "--porcelain"]), "");
}
