#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
#[path = "../../arteld/tests/recorded_environments/mod.rs"]
mod recorded_environments;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::Path;

use daemon_stage::Place;
use recorded_environments::{
    recorded_environments, write_the_program_that_records_its_environment,
};
use task_console::{TASK, artel, arteld, printed_by};
use task_stage::TaskStage;

const REGISTER: [&str; 5] = ["project", "add", "web", "web-repository", "--no-check"];
const CHECK: [&str; 3] = ["project", "check", "web"];
const DRAFT: [&str; 4] = ["project", "check", "web", "--draft"];

const NEEDED_VARIABLE: &str = "DATABASE_URL";
const VALUE_OF_THE_NEEDED_VARIABLE: &str = "postgres://correct-horse-battery-staple";
const FOREIGN_VARIABLE: &str = "AWS_SECRET_ACCESS_KEY";
const VALUE_OF_THE_FOREIGN_VARIABLE: &str = "key-of-the-human-that-nobody-listed";

const TESTS_THAT_NEED_THE_VARIABLE: &str = r#"record-environment gate
if [ -z "$DATABASE_URL" ]; then
    echo "DATABASE_URL is not set"
    exit 1
fi
"#;

const WORKFLOW_OF_THE_PROJECT: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["sh scripts/test.sh"]
"#;

const CONFIG_WITHOUT_THE_LIST: &str = "[worktree]\nsetup = [\"record-environment setup\"]\n";

const REMARK_ABOUT_THE_VARIABLE: &str = "
environment\tok
\tpassed\tHOME, PATH
\tremark\tscripts/test.sh mentions DATABASE_URL, which is set in arteld but not passed to commands: \
name it in `env` of [safety] in config.toml
";

const RED_GATE_WITH_THE_HINT: &str = "
repeatability\tproblem
\tproblem\t`sh scripts/test.sh` is red in both copies
\tend of the output\tboth copies
\t\tDATABASE_URL is not set
\t\tartel: the command or its output mentions DATABASE_URL: set in arteld but not passed. \
If the command needs such a variable, name it in `env` of [safety] in config.toml of the project.
";

const LIST_PROPOSED_BY_THE_DRAFT: &str = "
[safety]
# Proposed by `artel project check`:
# Not turned on, the check went without these variables:
# env = [\"DATABASE_URL\"]
";

fn stage_whose_daemon_knows_both_variables() -> TaskStage {
    let mut stage = TaskStage::with_one_agent(arteld(), "work-committed-at-once");
    write_the_program_that_records_its_environment(&stage);
    stage.start_the_agent_by_shell(&format!(
        "record-environment agent; exec {}",
        stage.shell_command_playing("work-committed-at-once")
    ));
    stage.commit_into_repository("scripts/test.sh", TESTS_THAT_NEED_THE_VARIABLE);
    stage.stage.write_into_data_directory(
        "projects/web/workflows/feature.toml",
        WORKFLOW_OF_THE_PROJECT,
    );
    stage.write_project_config(CONFIG_WITHOUT_THE_LIST);
    stage.stop_daemon();
    let variables = [
        ("HOME", stage.stage.home_directory().into_os_string()),
        ("PATH", stage.stage.path_with_the_programs()),
        (
            NEEDED_VARIABLE,
            OsString::from(VALUE_OF_THE_NEEDED_VARIABLE),
        ),
        (
            FOREIGN_VARIABLE,
            OsString::from(VALUE_OF_THE_FOREIGN_VARIABLE),
        ),
    ];
    stage.start_daemon_again_with_only(&variables);
    stage
}

fn environments_recorded_since(
    stage: &TaskStage,
    earlier: &[(String, BTreeMap<String, String>)],
) -> Vec<(String, BTreeMap<String, String>)> {
    let mut environments = recorded_environments(stage);
    for environment in earlier {
        let position = environments
            .iter()
            .position(|recorded| recorded == environment)
            .unwrap();
        environments.remove(position);
    }
    environments
}

fn assert_no_file_holds_a_value(directory: &Path) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            assert_no_file_holds_a_value(&path);
        } else if path.is_file() {
            let text = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
            assert_no_value_in(&path.display().to_string(), &text);
        }
    }
}

fn assert_no_value_in(place: &str, text: &str) {
    for value in [VALUE_OF_THE_NEEDED_VARIABLE, VALUE_OF_THE_FOREIGN_VARIABLE] {
        assert!(!text.contains(value), "{place} holds a value:\n{text}");
    }
}

#[test]
fn a_project_is_led_from_a_gate_without_its_variable_to_a_task_whose_every_command_has_it() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage_whose_daemon_knows_both_variables();
    let registration = printed_by(&stage, &REGISTER);

    let red_check = artel(&stage, &CHECK);
    let draft = printed_by(&stage, &DRAFT);

    assert_eq!(red_check.exit_code, Some(3), "{}", red_check.errors);
    for expected in [REMARK_ABOUT_THE_VARIABLE, RED_GATE_WITH_THE_HINT] {
        assert!(red_check.output.contains(expected), "{}", red_check.output);
    }
    assert!(draft.starts_with(CONFIG_WITHOUT_THE_LIST), "{draft}");
    assert!(draft.contains(LIST_PROPOSED_BY_THE_DRAFT), "{draft}");

    stage.write_project_config(&draft.replace("# env = ", "env = "));
    let green_check = printed_by(&stage, &CHECK);

    assert!(
        green_check.contains("\nenvironment\tok\n\tpassed\tDATABASE_URL, HOME, PATH\nfirst copy\t"),
        "{green_check}"
    );

    let recorded_by_the_checks = recorded_environments(&stage);
    let created = printed_by(
        &stage,
        &["task", "create", "web", "feature", "Add the cursor"],
    );
    stage.events_with(2, "copy_script_finished");
    let shown = printed_by(&stage, &["task", "show", TASK]);

    assert!(shown.contains("\nstate\tdone\n"), "{shown}");
    let recorded_by_the_task = environments_recorded_since(&stage, &recorded_by_the_checks);
    assert_eq!(
        recorded_by_the_task
            .iter()
            .map(|(command, _)| command.as_str())
            .collect::<Vec<_>>(),
        ["agent", "gate", "gate", "setup"]
    );
    for (command, environment) in &recorded_by_the_task {
        assert_eq!(
            environment.get(NEEDED_VARIABLE).map(String::as_str),
            Some(VALUE_OF_THE_NEEDED_VARIABLE),
            "{command}"
        );
        assert!(!environment.contains_key(FOREIGN_VARIABLE), "{command}");
    }

    for (command, printed) in [
        ("project add", &registration),
        ("the red check", &red_check.output),
        ("the draft", &draft),
        ("the green check", &green_check),
        ("task create", &created),
        ("task show", &shown),
    ] {
        assert_no_value_in(command, printed);
    }
    assert_no_file_holds_a_value(&stage.stage.data_directory());
}
