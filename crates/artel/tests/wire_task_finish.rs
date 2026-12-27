#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use artel_proto::Event;
use daemon_stage::git;
use task_console::{
    TASK, answer, arteld, lines_of_the_branch_with_commits, number_of_the_last_attention,
    printed_by,
};
use task_stage::{SCRIPTED_AGENT, TaskStage, name_of};

const TWO_APPROVED_STEPS: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["test -f feature.txt"]
base_gate = false
approve = true

[[step]]
id = "polish"
role = "implement"
instruction = "Polish the feature."
gate = ["test -f polish.txt"]
base_gate = false
approve = true
"#;

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["test -f feature.txt"]
base_gate = false
"#;

const PROTECTION_OF_THE_GATE: &str = r#"
[gate]
protect = ["tests/**"]
count = "ls tests | wc -l"
"#;

const BRANCH_OF_THE_TASK: &str = "task/1-add-the-cursor";

const EVENTS_OF_THE_COURSE: [&str; 7] = [
    "turn_started",
    "branch_checked",
    "branch_sync_finished",
    "gate_finished",
    "step_checked",
    "attention_raised",
    "task_closed",
];

fn register_the_project_and_create_the_task(stage: &TaskStage) {
    printed_by(
        stage,
        &["project", "add", "web", "web-repository", "--no-check"],
    );
    printed_by(
        stage,
        &["task", "create", "web", "feature", "Add the cursor"],
    );
}

fn commit_of_main(stage: &TaskStage) -> String {
    git(&stage.repository(), &["rev-parse", "main"])
}

fn commits_of_main_missing_on_the_branch(stage: &TaskStage) -> String {
    git(
        &stage.repository(),
        &["rev-list", &format!("{BRANCH_OF_THE_TASK}..main")],
    )
}

fn file_of_the_branch(stage: &TaskStage, file: &str) -> String {
    git(
        &stage.repository(),
        &["show", &format!("{BRANCH_OF_THE_TASK}:{file}")],
    )
}

fn course_of_the_task(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .map(name_of)
        .filter(|name| EVENTS_OF_THE_COURSE.contains(&name.as_str()))
        .collect()
}

fn approval_without_findings(attention: u64, step: &str) -> String {
    format!(
        "web/1\titem {attention}\tapproval\tstep {step}\tApprove step `{step}`?\n\
         \trationale\tThe gate of the step passed.\n\
         \toption approve\tApprove the step\n\
         \toption reject\tReject it and return to step `{step}`\n"
    )
}

fn clean_copy_of_the_done_task(stage: &TaskStage) -> String {
    format!(
        "web/1\t{}\tbranch {BRANCH_OF_THE_TASK}\tclean\ttask done\n",
        stage.copy_directory().display()
    )
}

#[test]
fn task_that_met_a_moving_main_branch_ends_with_a_clean_branch_on_top_of_it() {
    let stage = TaskStage::with_one_agent(arteld(), "task-finish");
    stage.commit_into_repository("tests/login.txt", "strict\n");
    stage.commit_into_repository("tests/logout.txt", "strict\n");
    let commits_to_main_before_the_work = [
        stage.shell_command_committing_into_repository("tests/login.txt", "stricter"),
        stage.shell_command_removing_from_repository("tests/logout.txt"),
    ];
    stage.write_project_config(&format!(
        "{PROTECTION_OF_THE_GATE}\n[worktree]\nsetup = {commits_to_main_before_the_work:?}\n"
    ));
    stage.write_workflow("feature", TWO_APPROVED_STEPS);
    let base_of_the_copy = commit_of_main(&stage);
    register_the_project_and_create_the_task(&stage);

    let events = stage.events_with_attention(1, "approval");
    let first_step = number_of_the_last_attention(&events, "approval");
    let first_step_shown = printed_by(&stage, &["attention", "list"]);
    printed_by(&stage, &["review", "approve", TASK]);

    let events = stage.events_with_attention(2, "approval");
    let last_step = number_of_the_last_attention(&events, "approval");
    let last_step_shown = printed_by(&stage, &["attention", "list"]);
    stage.commit_into_repository("feature.txt", "feed\n");
    let main_with_the_conflict = commit_of_main(&stage);
    printed_by(&stage, &["review", "approve", TASK]);

    let events = stage.events_with_attention(3, "approval");
    let step_after_the_conflict = number_of_the_last_attention(&events, "approval");
    let step_after_the_conflict_shown = printed_by(&stage, &["attention", "list"]);
    printed_by(&stage, &["review", "approve", TASK]);

    let events = stage.events_with(2, "copy_script_finished");
    let shown = printed_by(&stage, &["task", "show", TASK]);

    assert_eq!(
        first_step_shown,
        approval_without_findings(first_step, "implement")
    );
    assert_eq!(
        last_step_shown,
        approval_without_findings(last_step, "polish")
    );
    assert_eq!(
        step_after_the_conflict_shown,
        approval_without_findings(step_after_the_conflict, "polish")
    );
    assert_eq!(
        course_of_the_task(&events),
        [
            "turn_started",
            "branch_checked",
            "branch_sync_finished",
            "branch_checked",
            "gate_finished",
            "step_checked",
            "attention_raised",
            "turn_started",
            "branch_checked",
            "turn_started",
            "branch_checked",
            "gate_finished",
            "step_checked",
            "attention_raised",
            "branch_checked",
            "branch_sync_finished",
            "turn_started",
            "branch_checked",
            "gate_finished",
            "step_checked",
            "attention_raised",
            "branch_checked",
            "task_closed",
        ]
    );
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 4);
    assert_eq!(printed_by(&stage, &["attention", "list"]), "");
    assert_eq!(
        shown,
        format!(
            "web/1\tAdd the cursor\n\
             workflow\tfeature\n\
             state\tdone\n\
             turns\t4\n\
             copy\t{}\tbranch {BRANCH_OF_THE_TASK}\tbase {base_of_the_copy}\n\
             {}\
             step\timplement\tpassed\tauto\trole implement\t\
             gate passed on attempt 1: test -f feature.txt\n\
             step\tpolish\tpassed\tauto\trole implement\t\
             gate passed on attempt 2: test -f polish.txt\n",
            stage.copy_directory().display(),
            lines_of_the_branch_with_commits(&stage, &["Add the cursor", "Polish the cursor"])
        )
    );
    assert_eq!(
        printed_by(&stage, &["worktree", "list", "web"]),
        clean_copy_of_the_done_task(&stage)
    );
    assert_eq!(commits_of_main_missing_on_the_branch(&stage), "");
    assert_eq!(
        file_of_the_branch(&stage, "feature.txt"),
        "cursor of the feed"
    );
    assert_eq!(file_of_the_branch(&stage, "tests/login.txt"), "stricter");
    assert_eq!(commit_of_main(&stage), main_with_the_conflict);
    assert_eq!(git(&stage.repository(), &["status", "--porcelain"]), "");
}

#[test]
fn refused_sync_leaves_the_branch_behind_and_the_closed_task_says_so() {
    let stage = TaskStage::with_one_agent(arteld(), "work-committed-at-once");
    let commit_to_main = stage.shell_command_committing_into_repository("main.txt", "from main");
    stage.write_project_config(&format!(
        "sync = \"ask\"\n[worktree]\nsetup = [{commit_to_main:?}]\n"
    ));
    stage.write_workflow("feature", ONE_STEP);
    register_the_project_and_create_the_task(&stage);

    let events = stage.events_with_attention(1, "branch_behind");
    let lag = number_of_the_last_attention(&events, "branch_behind");
    let lag_shown = printed_by(&stage, &["attention", "list"]);
    answer(&stage, lag, "continue");
    let events = stage.events_with(2, "copy_script_finished");
    let shown = printed_by(&stage, &["task", "show", TASK]);

    assert_eq!(
        lag_shown,
        format!(
            "web/1\titem {lag}\tbranch_behind\tstep implement\t\
             Branch `{BRANCH_OF_THE_TASK}` is 1 commit behind the main branch. \
             Bring it up to date before step `implement` goes on?\n\
             \trationale\tThe project says `sync = \"ask\"`, \
             so the harness does not choose by itself.\n\
             \toption rebase\tRebase the branch onto the main branch\n\
             \toption merge\tMerge the main branch into it\n\
             \toption continue\tGo on without it until the main branch moves again\n\
             \toption abandon\tAbandon the task\n"
        )
    );
    assert_eq!(
        course_of_the_task(&events),
        [
            "turn_started",
            "branch_checked",
            "attention_raised",
            "gate_finished",
            "step_checked",
            "task_closed",
        ]
    );
    assert!(shown.contains("\nstate\tdone\n"), "{shown}");
    assert!(
        shown.contains(&format!(
            "\nbranch\t{BRANCH_OF_THE_TASK}\tcommits 1\t\
             behind the main branch by 1\tsync refused\n"
        )),
        "{shown}"
    );
    assert_eq!(
        commits_of_main_missing_on_the_branch(&stage),
        commit_of_main(&stage)
    );
    assert_eq!(
        printed_by(&stage, &["worktree", "list", "web"]),
        clean_copy_of_the_done_task(&stage)
    );
}
