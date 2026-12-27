#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::fs;

use task_console::{arteld, printed_by};
use task_stage::{TaskStage, events_named, wait_until};

const STEP_FOR_THE_HUMAN: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
approve = true
"#;

fn write_the_script_that_approves_the_step(stage: &TaskStage) {
    let root = stage.root();
    fs::write(
        root.join("approve-later.sh"),
        format!(
            "cd '{root}'\n\
             until test -e approve-now; do sleep 0.05; done\n\
             '{artel}' --config-dir '{config}' review approve web/1 > printed.txt 2>&1\n\
             echo $? > exit-code.txt\n",
            root = root.display(),
            artel = env!("CARGO_BIN_EXE_artel"),
            config = stage.stage.config_directory().display(),
        ),
    )
    .unwrap();
}

#[test]
fn agent_cannot_approve_its_own_step_with_the_console_and_the_human_can() {
    let stage = TaskStage::with_one_agent(arteld(), "self-approval");
    stage.write_workflow("feature", STEP_FOR_THE_HUMAN);
    write_the_script_that_approves_the_step(&stage);
    printed_by(
        &stage,
        &["project", "add", "web", "web-repository", "--no-check"],
    );
    printed_by(
        &stage,
        &["task", "create", "web", "feature", "Add the cursor"],
    );
    stage.events_with_attention(1, "approval");

    fs::write(stage.root().join("approve-now"), "").unwrap();
    let exit_code_file = stage.root().join("exit-code.txt");
    wait_until("the console of the agent to end", || {
        fs::read_to_string(&exit_code_file).is_ok_and(|written| written.ends_with('\n'))
            || !events_named(&stage.events_of_the_task(), "task_closed").is_empty()
    });

    let events = stage.events_of_the_task();
    assert_eq!(
        events_named(&events, "step_approved").len(),
        0,
        "the agent approved its own step"
    );
    assert_eq!(
        fs::read_to_string(stage.root().join("printed.txt")).unwrap(),
        "artel: agent `scripted` started this command: only the human operates artel\n"
    );
    assert_eq!(fs::read_to_string(&exit_code_file).unwrap(), "1\n");

    let approved = printed_by(&stage, &["review", "approve", "web/1"]);
    stage.events_with(1, "task_closed");
    let listed = printed_by(&stage, &["task", "list"]);

    assert_eq!(approved, "web/1\ton step implement\tAdd the cursor\n");
    assert_eq!(listed, "web/1\tdone\tAdd the cursor\n");
}
