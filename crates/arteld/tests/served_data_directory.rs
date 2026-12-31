mod daemon_stage;

use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};

use artel_proto::{AttentionReason, AttentionSubject, OperatorClient};
use daemon_stage::{DaemonStage, LONGEST_WAIT, Place};
use rustix::process::Signal;

const PROJECTS: [&str; 2] = ["docs", "web"];

struct StageWithProjects {
    stage: DaemonStage,
}

impl StageWithProjects {
    async fn served_and_killed() -> Self {
        let stage = DaemonStage::new(env!("CARGO_BIN_EXE_arteld"));
        let daemon = stage.start_daemon();
        let mut client = client_of(&stage.operator_socket()).await;
        for project in PROJECTS {
            let repository = stage.repository(&format!("{project}-repository"));
            soon(client.add_project(project, &repository))
                .await
                .unwrap();
        }
        daemon.stop_with(Signal::KILL);
        Self { stage }
    }

    fn other_data(&self) -> PathBuf {
        self.stage.root().join("other-data")
    }

    fn replace_in_the_shared_config(&self, written: &str, replacement: &str) {
        let config = self.stage.shared_config();
        assert_eq!(config.matches(written).count(), 1, "{config}");
        fs::write(
            self.stage.shared_config_file(),
            config.replace(written, replacement),
        )
        .unwrap();
    }

    fn line_with_the_data_directory(&self) -> String {
        format!("data_dir = {:?}\n", self.stage.data_directory())
    }

    fn move_the_data_to(&self, data_directory: &Path) {
        self.replace_in_the_shared_config(
            &self.line_with_the_data_directory(),
            &format!("data_dir = {data_directory:?}\n"),
        );
    }

    fn refusal_naming(&self, configured: &str) -> String {
        format!(
            "arteld: by the shared config the data directory is {configured}, \
             but arteld keeps its data in {}: put `data_dir` back, or, if you chose \
             the new directory yourself, remove {} and start arteld again\n",
            self.stage.data_directory().display(),
            self.stage.daemon_record().directory().display()
        )
    }

    fn assert_the_start_is_refused_with(&self, refusal: &str) {
        let journals_before = PROJECTS.map(|project| self.stage.events_of(project));

        let exit = self.stage.daemon_that_does_not_start();

        assert!(!exit.status.success());
        assert_eq!(exit.printed_errors, refusal);
        assert_eq!(
            PROJECTS.map(|project| self.stage.events_of(project)),
            journals_before
        );
        assert_eq!(
            self.stage.daemon_record().data_directory(),
            Some(self.stage.data_directory().as_path())
        );
    }
}

async fn soon<Awaited>(awaited: impl Future<Output = Awaited>) -> Awaited {
    tokio::time::timeout(LONGEST_WAIT, awaited)
        .await
        .expect("the daemon did not answer in time")
}

async fn client_of(socket: &Path) -> OperatorClient {
    soon(OperatorClient::connect(socket)).await.unwrap()
}

#[tokio::test]
async fn start_with_another_data_directory_is_refused_until_the_line_is_put_back() {
    let served = StageWithProjects::served_and_killed().await;
    let accepted_config = served.stage.shared_config();
    let with_too_long_a_socket = served.stage.root().join("d".repeat(100));

    for other in [served.other_data(), with_too_long_a_socket] {
        served.move_the_data_to(&other);
        served.assert_the_start_is_refused_with(&served.refusal_naming(other.to_str().unwrap()));
        assert!(!other.exists(), "{}", other.display());
        fs::write(served.stage.shared_config_file(), &accepted_config).unwrap();
    }
    let _daemon = served.stage.start_daemon();

    let mut client = client_of(&served.stage.operator_socket()).await;
    assert_eq!(soon(client.list_attention()).await.unwrap(), []);
}

#[tokio::test]
async fn start_without_the_line_about_the_data_directory_is_refused_as_well() {
    let served = StageWithProjects::served_and_killed().await;
    let default_directory = served.stage.home_directory().join(".local/share/artel");

    served.replace_in_the_shared_config(&served.line_with_the_data_directory(), "");

    served.assert_the_start_is_refused_with(
        &served.refusal_naming(default_directory.to_str().unwrap()),
    );
    assert!(!default_directory.exists());
}

#[tokio::test]
async fn second_arteld_is_refused_another_data_directory_while_the_first_works() {
    let served = StageWithProjects::served_and_killed().await;
    let _daemon = served.stage.start_daemon();

    served.move_the_data_to(&served.other_data());

    served.assert_the_start_is_refused_with(
        &served.refusal_naming(served.other_data().to_str().unwrap()),
    );
    assert!(!served.other_data().exists());
}

#[tokio::test]
async fn control_characters_of_the_data_directory_are_shown_in_the_refusal() {
    let served = StageWithProjects::served_and_killed().await;

    served.replace_in_the_shared_config(
        &served.line_with_the_data_directory(),
        "data_dir = \"/other\\u001b[2J\"\n",
    );

    served.assert_the_start_is_refused_with(&served.refusal_naming("/other\\u{1b}[2J"));
}

#[tokio::test]
async fn another_spelling_of_the_data_directory_is_the_same_directory() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let served = StageWithProjects::served_and_killed().await;

    served.move_the_data_to(&served.stage.root().join("./data/"));
    let _daemon = served.stage.start_daemon();

    let mut client = client_of(&served.stage.operator_socket()).await;
    assert_eq!(soon(client.list_attention()).await.unwrap(), []);
}

#[tokio::test]
async fn new_data_directory_is_served_after_the_record_is_removed_with_questions_about_everything()
{
    let served = StageWithProjects::served_and_killed().await;
    let journals_before = PROJECTS.map(|project| served.stage.events_of(project));
    let other_data = served.other_data();

    served.move_the_data_to(&other_data);
    served.stage.forget_the_daemon_record();
    let _daemon = served.stage.start_daemon_with_data_in(&other_data);

    let mut client = client_of(&other_data.join("run/operator.sock")).await;
    let mut questions = soon(client.list_attention()).await.unwrap();
    let about_the_settings = questions.pop().unwrap();
    assert_eq!(about_the_settings.subject, AttentionSubject::Settings);
    assert!(
        about_the_settings.question.starts_with(&format!(
            "arteld has no record of the settings you accepted, so the shared config \
             and the files with settings in the data directory {} are shown whole. ",
            other_data.display()
        )),
        "{}",
        about_the_settings.question
    );
    assert_eq!(
        questions
            .iter()
            .map(|item| (item.subject.clone(), item.reason))
            .collect::<Vec<_>>(),
        PROJECTS.map(|project| (
            AttentionSubject::Journal {
                project: project.to_owned()
            },
            AttentionReason::UnverifiedJournal
        ))
    );
    for question in questions {
        assert!(
            question
                .question
                .contains(&format!("in the data directory {}: ", other_data.display())),
            "{}",
            question.question
        );
    }
    assert_eq!(
        served.stage.daemon_record().data_directory(),
        Some(other_data.as_path())
    );
    assert_eq!(
        PROJECTS.map(|project| served.stage.events_of(project)),
        journals_before
    );
}
