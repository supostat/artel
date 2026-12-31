#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
#[path = "../../arteld/tests/journal_in_the_past/mod.rs"]
mod journal_in_the_past;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::fs;
use std::path::Path;

use artel_proto::Event;
use daemon_stage::{Place, git};
use jiff::{SignedDuration, Timestamp};
use journal_in_the_past::leave_without_the_daemon_for;
use task_console::{arteld, printed_by};
use task_stage::{SCRIPTED_AGENT, TaskStage, moments_of, wait_until};

const BRANCH_OF_THE_DONE_TASK: &str = "task/1-add-the-cursor";
const BRANCH_OF_THE_ABANDONED_TASK: &str = "task/2-describe-the-cursor";
const CHECKPOINT_OF_THE_ABANDONED_TASK: &str = "refs/checkpoints/2/before-removal";

const SECONDS_IN_A_DAY: i64 = 24 * 60 * 60;

const FEATURE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["test -f feature.txt"]
base_gate = false
"#;

fn commit_named(stage: &TaskStage, revision: &str) -> String {
    git(&stage.repository(), &["rev-parse", revision])
}

fn commits_of_both_branches(stage: &TaskStage) -> [String; 2] {
    [BRANCH_OF_THE_DONE_TASK, BRANCH_OF_THE_ABANDONED_TASK]
        .map(|branch| commit_named(stage, branch))
}

fn week_after_the_closing(events: &[Event], position: usize) -> Timestamp {
    moments_of(events, "task_closed")[position] + SignedDuration::from_secs(7 * SECONDS_IN_A_DAY)
}

fn listed_copies(stage: &TaskStage) -> String {
    printed_by(stage, &["worktree", "list", "web"])
}

fn holds(file: &Path, contents: &str) -> bool {
    fs::read_to_string(file).is_ok_and(|found| found == contents)
}

#[test]
fn copies_go_by_their_term_and_the_changes_of_an_abandoned_task_come_back() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let mut stage = TaskStage::with_one_agent(arteld(), "copy-term");
    stage.write_workflow("feature", FEATURE);
    printed_by(
        &stage,
        &["project", "add", "web", "web-repository", "--no-check"],
    );
    let main_commit = commit_named(&stage, "main");

    printed_by(
        &stage,
        &["task", "create", "web", "feature", "Add the cursor"],
    );
    stage.events_with(2, "copy_script_finished");
    printed_by(
        &stage,
        &["task", "create", "web", "feature", "Describe the cursor"],
    );
    let copy_of_the_done_task = stage.copy_directory();
    let copy_of_the_abandoned_task = copy_of_the_done_task.with_file_name("web-2");
    let copy_of_the_next_task = copy_of_the_done_task.with_file_name("web-3");
    wait_until("the uncommitted file of the second task", || {
        holds(
            &copy_of_the_abandoned_task.join("notes.txt"),
            "half of the notes\n",
        )
    });
    printed_by(&stage, &["task", "abandon", "web/2"]);
    let events_of_two_tasks = stage.events_with(4, "copy_script_finished");
    let commits_before_the_removal = commits_of_both_branches(&stage);

    let copies_without_a_term = listed_copies(&stage);
    stage.write_project_config("[worktree]\nkeep_days = 7\n");
    let copies_with_a_term = listed_copies(&stage);
    let copies_are_in_place = copy_of_the_done_task.exists() && copy_of_the_abandoned_task.exists();

    leave_without_the_daemon_for(8 * SECONDS_IN_A_DAY, &mut stage);
    let removals = moments_of(&stage.events_with(2, "copy_removed"), "copy_removed");
    let copies_after_the_term = listed_copies(&stage);
    let shown_done_task = printed_by(&stage, &["task", "show", "web/1"]);
    let shown_abandoned_task = printed_by(&stage, &["task", "show", "web/2"]);

    let done_copy = format!(
        "web/1\t{}\tbranch {BRANCH_OF_THE_DONE_TASK}\tclean\ttask done",
        copy_of_the_done_task.display()
    );
    let abandoned_copy = format!(
        "web/2\t{}\tbranch {BRANCH_OF_THE_ABANDONED_TASK}\tuncommitted changes\ttask abandoned",
        copy_of_the_abandoned_task.display()
    );
    assert_eq!(
        copies_without_a_term,
        format!("{done_copy}\n{abandoned_copy}\n")
    );
    assert_eq!(
        copies_with_a_term,
        format!(
            "{done_copy}\tremoval {}\n{abandoned_copy}\tremoval {}\n",
            week_after_the_closing(&events_of_two_tasks, 0),
            week_after_the_closing(&events_of_two_tasks, 1),
        )
    );
    assert!(copies_are_in_place);
    assert_eq!(copies_after_the_term, "");
    assert!(!copy_of_the_done_task.exists());
    assert!(!copy_of_the_abandoned_task.exists());
    assert_eq!(commits_of_both_branches(&stage), commits_before_the_removal);
    assert_eq!(
        shown_done_task,
        format!(
            "web/1\tAdd the cursor\n\
             workflow\tfeature\n\
             state\tdone\n\
             turns\t1\n\
             copy removed\t{}\tafter 7 days\n\
             branch\t{BRANCH_OF_THE_DONE_TASK}\tcommits 1\n\
             commit\t{}\tAgent\tAdd the cursor\n\
             step\timplement\tpassed\tauto\trole implement\t\
             gate passed on attempt 1: test -f feature.txt\n",
            removals[0], commits_before_the_removal[0],
        )
    );
    assert_eq!(
        shown_abandoned_task,
        format!(
            "web/2\tDescribe the cursor\n\
             workflow\tfeature\n\
             state\tabandoned\n\
             turns\t1\n\
             copy removed\t{}\tafter 7 days\t\
             uncommitted changes in {CHECKPOINT_OF_THE_ABANDONED_TASK}\n\
             branch\t{BRANCH_OF_THE_ABANDONED_TASK}\tnot checked\n\
             step\timplement\twaiting\tauto\trole implement\t\
             gate not_run: test -f feature.txt\n",
            removals[1],
        )
    );

    printed_by(&stage, &["review", "remark", "web/2", "Finish the notes"]);
    let reopened = printed_by(&stage, &["task", "reopen", "web/2"]);
    let events = stage.events_with(6, "copy_script_finished");
    let shown_next_task = printed_by(&stage, &["task", "show", "web/3"]);

    assert_eq!(
        reopened,
        "web/3\ton step implement\tDescribe the cursor\tcontinues web/2\n"
    );
    let draft_commit = &commits_before_the_removal[1];
    assert_eq!(
        shown_next_task,
        format!(
            "web/3\tDescribe the cursor\n\
             workflow\tfeature\n\
             state\tdone\n\
             continues\tweb/2\n\
             uncommitted changes\tcarried over from {CHECKPOINT_OF_THE_ABANDONED_TASK}\n\
             turns\t1\n\
             copy\t{}\tbranch {BRANCH_OF_THE_ABANDONED_TASK}\tbase {draft_commit}\n\
             branch\t{BRANCH_OF_THE_ABANDONED_TASK}\tcommits 2\t1 made before the task\n\
             commit\t{draft_commit}\tAgent\tDraft the description\tmade before the task\n\
             commit\t{}\tAgent\tFinish the notes\n\
             step\timplement\tpassed\tauto\trole implement\t\
             gate passed on attempt 1: test -f feature.txt\n",
            copy_of_the_next_task.display(),
            commit_named(&stage, BRANCH_OF_THE_ABANDONED_TASK),
        )
    );
    assert_eq!(
        git(
            &stage.repository(),
            &["show", &format!("{BRANCH_OF_THE_ABANDONED_TASK}:notes.txt")]
        ),
        "notes of the cursor"
    );
    assert_eq!(
        listed_copies(&stage),
        format!(
            "web/3\t{}\tbranch {BRANCH_OF_THE_ABANDONED_TASK}\tclean\ttask done\tremoval {}\n",
            copy_of_the_next_task.display(),
            week_after_the_closing(&events, 2),
        )
    );

    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 3);
    assert_eq!(printed_by(&stage, &["attention", "list"]), "");
    assert_eq!(commit_named(&stage, "main"), main_commit);
    assert_eq!(
        commit_named(&stage, BRANCH_OF_THE_DONE_TASK),
        commits_before_the_removal[0]
    );
    assert_eq!(git(&stage.repository(), &["status", "--porcelain"]), "");
}
