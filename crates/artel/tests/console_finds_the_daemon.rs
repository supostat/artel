#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::fs;
use std::path::PathBuf;

use task_console::{Printed, artel, arteld, printed_by};
use task_stage::{PROJECT, TaskStage};

const STEP_THE_HUMAN_APPROVES: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
approve = true
"#;

struct StageWithTheProject {
    stage: TaskStage,
    listed_project: String,
}

impl StageWithTheProject {
    fn where_nobody_works() -> Self {
        let stage = TaskStage::with_one_agent(arteld(), "operator-channel");
        stage.stage.write_program("commands-of-the-agent", "true");
        stage.write_workflow("feature", STEP_THE_HUMAN_APPROVES);
        printed_by(
            &stage,
            &["project", "add", PROJECT, "web-repository", "--no-check"],
        );
        let listed_project = printed_by(&stage, &["project", "list"]);
        Self {
            stage,
            listed_project,
        }
    }

    fn with_an_agent_at_work() -> Self {
        let served = Self::where_nobody_works();
        printed_by(
            &served.stage,
            &["task", "create", PROJECT, "feature", "Add the cursor"],
        );
        served.stage.events_with_attention(1, "approval");
        served
    }

    fn data(&self) -> PathBuf {
        self.stage.stage.data_directory()
    }

    fn other_data(&self) -> PathBuf {
        self.stage.root().join("other-data")
    }

    fn write_the_shared_config(&self, content: &str) {
        fs::write(self.stage.stage.shared_config_file(), content).unwrap();
    }

    fn move_the_data_to(&self, data_directory: &str) {
        self.write_the_shared_config(&format!("data_dir = \"{data_directory}\"\n"));
    }

    fn list_projects(&self) -> Printed {
        artel(&self.stage, &["project", "list"])
    }

    fn warning_about(&self, configured: &str) -> String {
        format!(
            "artel: warning: by the shared config the data directory is {configured}, \
             but arteld keeps its data in {}: looking for arteld there\n",
            self.data().display()
        )
    }

    fn assert_the_project_is_listed_with(&self, errors: &str) {
        let printed = self.list_projects();
        assert_eq!(printed.errors, errors);
        assert_eq!(printed.output, self.listed_project);
        assert_eq!(printed.exit_code, Some(0));
    }

    fn assert_nothing_is_done_with(&self, errors: &str) {
        let printed = self.list_projects();
        assert_eq!(printed.errors, errors);
        assert_eq!(printed.output, "");
        assert_eq!(printed.exit_code, Some(1));
    }
}

#[test]
fn arteld_is_found_by_its_record_when_the_shared_config_names_another_directory() {
    let served = StageWithTheProject::with_an_agent_at_work();
    let accepted_config = served.stage.stage.shared_config();
    let other_data = served.other_data();

    served.move_the_data_to(other_data.to_str().unwrap());
    let warning = served.warning_about(other_data.to_str().unwrap());
    let attention = artel(&served.stage, &["attention", "list"]);
    assert_eq!(attention.errors, warning);
    assert!(
        attention.output.contains("settings\titem "),
        "{}",
        attention.output
    );
    assert_eq!(attention.exit_code, Some(0));
    served.assert_the_project_is_listed_with(&warning);
    assert!(!other_data.exists());

    served.move_the_data_to("/other\\u001b[2J");
    served.assert_the_project_is_listed_with(&served.warning_about("/other\\u{1b}[2J"));

    served.write_the_shared_config(&accepted_config);
    served.assert_the_project_is_listed_with("");
}

#[test]
fn arteld_is_found_by_its_record_when_the_shared_config_cannot_be_read() {
    let served = StageWithTheProject::with_an_agent_at_work();

    served.write_the_shared_config("data_dir = [broken\u{1b}[2J");
    let printed = served.list_projects();

    assert_eq!(printed.exit_code, Some(0));
    assert_eq!(printed.output, served.listed_project);
    assert!(
        printed.errors.starts_with(&format!(
            "artel: warning: looking for arteld in {}, where it keeps its data: \
             the shared config cannot be read: {} is not valid TOML: ",
            served.data().display(),
            served.stage.stage.shared_config_file().display()
        )),
        "{}",
        printed.errors
    );
    assert!(
        printed
            .errors
            .contains("\n1 | data_dir = [broken\\u{1b}[2J\n"),
        "{}",
        printed.errors
    );
    assert!(!printed.errors.contains('\u{1b}'));
}

#[test]
fn arteld_found_by_its_record_says_itself_that_it_does_not_move_when_nobody_works() {
    let served = StageWithTheProject::where_nobody_works();
    let other_data = served.other_data();

    served.move_the_data_to(other_data.to_str().unwrap());

    served.assert_nothing_is_done_with(&format!(
        "{}artel: arteld refused: by the shared config the data directory is now {}, \
         but this arteld serves {} and does not change its data directory\n",
        served.warning_about(other_data.to_str().unwrap()),
        other_data.display(),
        served.data().display()
    ));
}

#[test]
fn arteld_without_a_record_is_found_by_the_shared_config() {
    let served = StageWithTheProject::where_nobody_works();

    served.stage.stage.forget_the_daemon_record();
    served.assert_the_project_is_listed_with("");

    served.write_the_shared_config("data_dir = [broken");
    let printed = served.list_projects();
    assert_eq!(printed.exit_code, Some(1));
    assert_eq!(printed.output, "");
    assert!(
        printed.errors.starts_with(&format!(
            "artel: {} is not valid TOML: ",
            served.stage.stage.shared_config_file().display()
        )),
        "{}",
        printed.errors
    );
}

#[test]
fn only_arteld_of_the_record_is_asked_even_when_it_does_not_answer() {
    let mut served = StageWithTheProject::where_nobody_works();
    let another = StageWithTheProject::where_nobody_works();
    let another_data = another.data();
    served.stage.stop_daemon();

    served.move_the_data_to(another_data.to_str().unwrap());

    served.assert_nothing_is_done_with(&format!(
        "{}artel: arteld is not running: nothing listens on {}\n",
        served.warning_about(another_data.to_str().unwrap()),
        served.stage.stage.operator_socket().display()
    ));
}
