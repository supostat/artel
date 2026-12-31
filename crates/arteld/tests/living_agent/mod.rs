#![allow(dead_code)]

use std::fs;
use std::path::Path;

use artel_core::data_directory::{AcceptedFiles, DataDirectory};
use artel_core::settings::SharedConfig;
use artel_proto::{Event, EventKind, ListedAttention, Occurrence, OperatorClient, TaskAddress};
use jiff::Timestamp;
use toml_edit::DocumentMut;

use crate::daemon_stage::write;
use crate::task_client::{
    client_after_a_restart, client_with_the_project, created_task, question_about_the_files, soon,
};
use crate::task_stage::{PROJECT, TaskStage, events_named};

pub const CONFIG_OF_THE_PROJECT: &str = "projects/web/config.toml";
pub const TEMPLATE: &str = "workflows/feature.toml";
pub const AGENT_AT_WORK: &str = "agent `scripted` of task web/1";
pub const SOMEBODY_HIDDEN: &str = "somebody the unverified journal of project `web` may hide";
pub const NEIGHBOUR: &str = "docs";
pub const LONGER_GATE: &str = "[gate]\ntimeout = \"5m\"\n";

pub const STEP_THE_HUMAN_APPROVES: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
approve = true
"#;

pub const PLAN_WITH_A_SERVER: &str = r#"
[[step]]
id = "plan"
instruction = "Write the plan."
gate = ["exec sleep 300 > /dev/null 2>&1 & echo $! > ../server.pid"]
base_gate = false
"#;

pub struct StageWithALivingAgent {
    pub stage: TaskStage,
    pub task: TaskAddress,
}

impl StageWithALivingAgent {
    pub async fn between_its_turns() -> (Self, OperatorClient) {
        let (living, client) = Self::with_an_agent_that_runs("true").await;
        living.stage.events_with_attention(1, "approval");
        (living, client)
    }

    pub async fn with_an_agent_that_runs(commands_of_the_agent: &str) -> (Self, OperatorClient) {
        let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "operator-channel");
        Self::on(stage, commands_of_the_agent).await
    }

    pub async fn on(stage: TaskStage, commands_of_the_agent: &str) -> (Self, OperatorClient) {
        stage
            .stage
            .write_program("commands-of-the-agent", commands_of_the_agent);
        stage.write_workflow("feature", STEP_THE_HUMAN_APPROVES);
        let mut client = client_with_the_project(&stage).await;
        let task = created_task(&mut client, "feature").await;
        stage.events_with(1, "turn_ended");
        (Self { stage, task }, client)
    }

    pub async fn beside_a_neighbour() -> Self {
        let (living, mut client) = Self::between_its_turns().await;
        let repository = living.stage.stage.repository("docs-repository");
        soon(client.add_project(NEIGHBOUR, &repository))
            .await
            .unwrap();
        living
    }

    pub async fn started_again(&mut self) -> OperatorClient {
        self.stage.start_daemon_again();
        client_after_a_restart(&self.stage).await
    }

    pub fn write(&self, path_in_the_data_directory: &str, content: &str) {
        self.stage
            .stage
            .write_into_data_directory(path_in_the_data_directory, content);
    }

    pub fn text(&self, path_in_the_data_directory: &str) -> Option<String> {
        fs::read_to_string(
            self.stage
                .stage
                .data_directory()
                .join(path_in_the_data_directory),
        )
        .ok()
    }

    pub fn add_to_the_shared_config(&self, addition: &str) {
        let config = format!("{}{addition}", self.stage.stage.shared_config());
        fs::write(self.stage.stage.shared_config_file(), config).unwrap();
    }

    pub fn name_of_the_shared_config(&self) -> String {
        self.stage
            .stage
            .shared_config_file()
            .to_str()
            .unwrap()
            .to_owned()
    }

    pub fn leave_the_project_out_of_the_shared_config(&self) {
        leave_the_project_out_of_the_shared_config(&self.stage);
    }

    pub fn occurrence_of(&self, kind: EventKind) -> Occurrence {
        Occurrence {
            config_revision: Some(self.stage.stage.data_revision()),
            ..Occurrence::new(Timestamp::now(), kind)
        }
    }

    pub fn acceptance_of_the_files_on_the_disk(&self) -> Occurrence {
        let data_directory = DataDirectory::at(self.stage.stage.data_directory());
        let accepted_files = AcceptedFiles::taken_from_the_disk(&data_directory).unwrap();
        self.occurrence_of(EventKind::SettingsChanged {
            shared_config_sha256: SharedConfig::on_the_disk(&self.stage.stage.config_directory())
                .sha256(),
            accepted_files_sha256: Some(accepted_files.sha256()),
        })
    }

    pub fn events_named(&self, kind_name: &str) -> Vec<Event> {
        events_named(&self.stage.events(), kind_name)
            .into_iter()
            .cloned()
            .collect()
    }
}

pub fn leave_the_project_out_of_the_shared_config(task_stage: &TaskStage) {
    let mut config: DocumentMut = task_stage.stage.shared_config().parse().unwrap();
    config["projects"]
        .as_table_like_mut()
        .unwrap()
        .remove(PROJECT)
        .unwrap();
    write(&task_stage.stage.shared_config_file(), &config.to_string());
}

pub fn asked_without_a_record(data_directory: &Path) -> String {
    format!(
        "arteld has no record of the settings you accepted, so the shared config and the files \
         with settings in the data directory {} are shown whole. \
         They have no force until you answer. ",
        data_directory.display()
    )
}

pub async fn asked(client: &mut OperatorClient) -> ListedAttention {
    question_about_the_files(client)
        .await
        .expect("arteld asks about the changed files")
}

pub fn options_of(question: &ListedAttention) -> Vec<&str> {
    question
        .options
        .iter()
        .map(|option| option.id.as_str())
        .collect()
}
