mod daemon_stage;
mod readiness_stage;
mod repository_traces;
mod task_client;
mod task_stage;

use std::fs;
use std::os::unix::fs::symlink;
use std::process::Command;

use artel_proto::{
    AnsweredAttention, AttentionOption, AttentionReason, AttentionSubject, ChoiceAboutFiles,
    ChosenAnswer, Event, EventKind, ListedAttention, OperatorClient, TaskAddress,
};
use daemon_stage::git;
use readiness_stage::ReadinessStage;
use task_client::{
    accept_the_changed_files, answer_about_the_files, client_with_the_project, created_task,
    question_about_the_files, refusal_of, soon,
};
use task_stage::{
    PROJECT, TASK_TITLE, TaskStage, events_named, names_of, process_is_alive, wait_until,
};

const STEP_THE_HUMAN_APPROVES: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
approve = true
"#;

const ANOTHER_STEP: &str = r#"
[[step]]
id = "describe"
instruction = "Describe the feature."
"#;

const PLAN_WITH_A_SERVER: &str = r#"
[[step]]
id = "plan"
instruction = "Write the plan."
gate = ["exec sleep 300 > /dev/null 2>&1 & echo $! > ../server.pid"]
base_gate = false
"#;

const PLAN: &str = r#"
[[step]]
id = "plan"
instruction = "Write the plan."
"#;

const CONFIG_OF_THE_PROJECT: &str = "projects/web/config.toml";
const TEMPLATE: &str = "workflows/feature.toml";
const AGENT_AT_WORK: &str = "agent `scripted` of task web/1";
const LONGER_GATE: &str = "[gate]\ntimeout = \"5m\"\n";

struct StageWithALivingAgent {
    stage: TaskStage,
    task: TaskAddress,
}

impl StageWithALivingAgent {
    async fn between_its_turns() -> (Self, OperatorClient) {
        let (living, client) = Self::with_an_agent_that_runs("true").await;
        living.stage.events_with_attention(1, "approval");
        (living, client)
    }

    async fn with_an_agent_that_runs(commands_of_the_agent: &str) -> (Self, OperatorClient) {
        let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "operator-channel");
        stage
            .stage
            .write_program("commands-of-the-agent", commands_of_the_agent);
        stage.write_workflow("feature", STEP_THE_HUMAN_APPROVES);
        let mut client = client_with_the_project(&stage).await;
        let task = created_task(&mut client, "feature").await;
        stage.events_with(1, "turn_ended");
        (Self { stage, task }, client)
    }

    fn write(&self, path_in_the_data_directory: &str, content: &str) {
        self.stage
            .stage
            .write_into_data_directory(path_in_the_data_directory, content);
    }

    fn text(&self, path_in_the_data_directory: &str) -> Option<String> {
        fs::read_to_string(
            self.stage
                .stage
                .data_directory()
                .join(path_in_the_data_directory),
        )
        .ok()
    }

    fn add_to_the_shared_config(&self, addition: &str) {
        let config = format!("{}{addition}", self.stage.stage.shared_config());
        fs::write(self.stage.stage.shared_config_file(), config).unwrap();
    }

    fn name_of_the_shared_config(&self) -> String {
        self.stage
            .stage
            .shared_config_file()
            .to_str()
            .unwrap()
            .to_owned()
    }

    fn events_named(&self, kind_name: &str) -> Vec<Event> {
        events_named(&self.stage.events(), kind_name)
            .into_iter()
            .cloned()
            .collect()
    }
}

async fn stage_with_a_turn_that_lasts_until_a_file(workflow: &str) -> (TaskStage, OperatorClient) {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "turn-until-a-file");
    stage.write_workflow("feature", workflow);
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;
    stage.events_with(1, "tool_call");
    (stage, client)
}

fn let_the_turn_end(stage: &TaskStage) {
    fs::write(stage.copy_directory().join("turn-may-end"), "").unwrap();
}

async fn asked(client: &mut OperatorClient) -> ListedAttention {
    question_about_the_files(client).await.unwrap()
}

async fn answered(
    client: &mut OperatorClient,
    item: u64,
    answer: ChosenAnswer,
) -> Result<AnsweredAttention, artel_proto::ClientError> {
    soon(client.answer_attention(AttentionSubject::Settings, item, answer)).await
}

fn accept() -> ChosenAnswer {
    ChosenAnswer::Option("accept".to_owned())
}

fn output_lines(question: &ListedAttention) -> Vec<&str> {
    question.output.as_ref().unwrap().lines().collect()
}

fn printed_by_the_shown(command: &str) -> String {
    let command = command.strip_prefix("see everything with: ").unwrap();
    let printed = Command::new("sh").args(["-c", command]).output().unwrap();
    assert!(printed.status.success());
    String::from_utf8(printed.stdout).unwrap()
}

#[tokio::test]
async fn settings_changed_by_the_agent_have_no_force_until_the_human_accepts_them() {
    let (living, mut client) = StageWithALivingAgent::with_an_agent_that_runs(
        "printf '[gate]\\ntimeout = \"5m\"\\n' > ../../config.toml",
    )
    .await;
    let data = &living.stage.stage;
    let revision_before = data.data_revision();

    let question = asked(&mut client).await;
    let changed_before_the_answer = living.events_named("settings_changed").len();
    accept_the_changed_files(&mut client).await;
    let revision_after = data.data_revision();

    assert_eq!(
        question,
        ListedAttention {
            subject: AttentionSubject::Settings,
            number: question.number,
            step: None,
            reason: AttentionReason::UnacceptedFiles,
            question: format!(
                "Files with settings changed while processes of artel worked: {AGENT_AT_WORK}. \
                 The changes have no force until you answer. Project `web` waits for the answer. \
                 Do you accept the changes?"
            ),
            options: vec![
                AttentionOption {
                    id: "accept".to_owned(),
                    label: "Accept the changes".to_owned(),
                },
                AttentionOption {
                    id: "revert".to_owned(),
                    label: "Put the accepted files back".to_owned(),
                },
            ],
            recommended: None,
            rationale: None,
            output: Some(
                [
                    "added projects/web/config.toml",
                    CONFIG_OF_THE_PROJECT,
                    "@@ -0,0 +1,2 @@",
                    "+[gate]",
                    "+timeout = \"5m\"",
                ]
                .join("\n")
            ),
        }
    );
    let [found] = &living.events_named("unaccepted_files_found")[..] else {
        panic!("the question is recorded once");
    };
    assert_eq!(
        found.occurrence.kind,
        EventKind::UnacceptedFilesFound {
            files: vec![CONFIG_OF_THE_PROJECT.to_owned()],
            at_work: vec![AGENT_AT_WORK.to_owned()],
        }
    );
    let events = living.stage.events();
    let position_of_the_decision = names_of(&events)
        .iter()
        .position(|name| name == "unaccepted_files_decided")
        .expect("the decision is recorded");
    let [decided, settings_changed, ..] = &events[position_of_the_decision..] else {
        panic!("the change of the settings is recorded after the decision");
    };
    assert_eq!(
        decided.occurrence.kind,
        EventKind::UnacceptedFilesDecided {
            choice: Some(ChoiceAboutFiles::Accept),
            revision_before: revision_before.clone(),
            revision_after: revision_after.clone(),
            rejected: None,
        }
    );
    assert_eq!(living.stage.body_text(decided), question.output.unwrap());
    assert_eq!(
        settings_changed.occurrence.kind,
        EventKind::SettingsChanged {
            shared_config_sha256: None
        }
    );
    assert_eq!(
        living.events_named("settings_changed").len(),
        changed_before_the_answer + 1
    );
    assert_ne!(revision_after, revision_before);
    assert_eq!(data.uncommitted_changes_of_data(), "");
    assert_eq!(question_about_the_files(&mut client).await, None);
}

#[tokio::test]
async fn template_changed_between_the_turns_of_a_living_agent_has_no_force_until_it_is_accepted() {
    let (living, mut client) = StageWithALivingAgent::between_its_turns().await;

    living.stage.write_workflow("feature", ANOTHER_STEP);
    let refusal = refusal_of(soon(client.create_task(PROJECT, "feature", TASK_TITLE, None)).await);
    let question = asked(&mut client).await;
    accept_the_changed_files(&mut client).await;
    let after_the_answer = created_task(&mut client, "feature").await;
    let shown = soon(client.show_task(&after_the_answer)).await.unwrap();

    assert!(
        question
            .question
            .contains("Every project waits for the answer"),
        "{}",
        question.question
    );
    assert!(
        refusal.starts_with("project `web` starts no new work until you answer"),
        "{refusal}"
    );
    assert_eq!(after_the_answer.task, living.task.task + 1);
    assert_eq!(shown.steps[0].id, "describe");
}

#[tokio::test]
async fn shared_config_changed_beside_a_living_agent_has_no_force_until_it_is_accepted() {
    let (living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let mut names_of_the_agents = Vec::new();

    living.add_to_the_shared_config(
        "[agents.another]\nkind = \"acp\"\ncommand = [\"another\"]\nenv = [\"PATH\"]\n",
    );
    for is_accepted in [false, true] {
        if is_accepted {
            accept_the_changed_files(&mut client).await;
        }
        let agents = soon(client.list_agents()).await.unwrap();
        names_of_the_agents.push(
            agents
                .into_iter()
                .map(|agent| agent.name)
                .collect::<Vec<_>>(),
        );
    }

    assert_eq!(
        names_of_the_agents,
        [vec!["scripted"], vec!["another", "scripted"]]
    );
    assert!(matches!(
        living.stage.events().last().unwrap().occurrence.kind,
        EventKind::SettingsChanged {
            shared_config_sha256: Some(_)
        }
    ));
}

#[tokio::test]
async fn rejected_changes_are_kept_in_git_and_the_accepted_files_come_back() {
    let (living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let data = &living.stage.stage;
    let accepted_config = data.shared_config();
    let accepted_template = living.text(TEMPLATE);
    let revision = data.data_revision();
    living.add_to_the_shared_config("# rejected\n");
    living.stage.write_workflow("feature", ANOTHER_STEP);
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);

    let question = asked(&mut client).await;
    let answer = answer_about_the_files(&mut client, "revert").await.unwrap();

    let reference = format!("refs/artel/rejected/{}", question.number);
    assert_eq!(
        answer,
        AnsweredAttention::WithRejectedFiles {
            rejected: reference.clone()
        }
    );
    assert_eq!(data.shared_config(), accepted_config);
    assert_eq!(living.text(TEMPLATE), accepted_template);
    assert_eq!(living.text(CONFIG_OF_THE_PROJECT), None);
    assert_eq!(data.data_revision(), revision);
    assert_eq!(
        git(
            &data.data_directory(),
            &["show", "--format=", "--name-status", &reference]
        ),
        "A\tprojects/web/config.toml\nM\trun/shared-config.toml\nM\tworkflows/feature.toml"
    );
    let decided = living.stage.events().pop().unwrap();
    assert_eq!(
        decided.occurrence.kind,
        EventKind::UnacceptedFilesDecided {
            choice: Some(ChoiceAboutFiles::Revert),
            revision_before: revision.clone(),
            revision_after: revision,
            rejected: Some(reference),
        }
    );
    assert_eq!(living.stage.body_text(&decided), question.output.unwrap());
    assert_eq!(question_about_the_files(&mut client).await, None);
    assert_eq!(living.events_named("unaccepted_files_found").len(), 1);
}

#[tokio::test]
async fn removed_file_and_a_file_replaced_by_a_link_come_back_as_they_were_accepted() {
    let (living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let data_directory = living.stage.stage.data_directory();
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    accept_the_changed_files(&mut client).await;
    let accepted_template = living.text(TEMPLATE);
    let target_of_the_link = living.stage.root().join("target-of-the-link");
    fs::write(&target_of_the_link, "# through the link\n").unwrap();

    fs::remove_file(data_directory.join(TEMPLATE)).unwrap();
    fs::remove_file(data_directory.join(CONFIG_OF_THE_PROJECT)).unwrap();
    symlink(
        &target_of_the_link,
        data_directory.join(CONFIG_OF_THE_PROJECT),
    )
    .unwrap();
    let question = asked(&mut client).await;
    answer_about_the_files(&mut client, "revert").await.unwrap();

    assert_eq!(
        output_lines(&question)[..2],
        [
            "changed projects/web/config.toml",
            "removed workflows/feature.toml"
        ]
    );
    assert_eq!(living.text(TEMPLATE), accepted_template);
    assert_eq!(
        living.text(CONFIG_OF_THE_PROJECT).as_deref(),
        Some(LONGER_GATE)
    );
    assert!(
        fs::symlink_metadata(data_directory.join(CONFIG_OF_THE_PROJECT))
            .unwrap()
            .is_file()
    );
    assert_eq!(
        fs::read_to_string(target_of_the_link).unwrap(),
        "# through the link\n"
    );
    assert_eq!(living.stage.stage.uncommitted_changes_of_data(), "");
}

#[tokio::test]
async fn server_left_by_a_gate_is_at_work_until_a_look_sees_its_end() {
    let (stage, mut client) = stage_with_a_turn_that_lasts_until_a_file(PLAN_WITH_A_SERVER).await;
    let file_with_the_pid = stage.copy_directory().with_file_name("server.pid");
    let_the_turn_end(&stage);
    stage.events_with(1, "task_closed");
    let agent = events_named(&stage.events(), "agent_started")
        .into_iter()
        .find_map(|event| match event.occurrence.kind {
            EventKind::AgentStarted { pid, .. } => Some(pid),
            _ => None,
        })
        .unwrap();
    wait_until("the agent to end", || !process_is_alive(agent));
    let server: u32 = fs::read_to_string(file_with_the_pid)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert_eq!(question_about_the_files(&mut client).await, None);

    stage.write_project_config(LONGER_GATE);
    let beside_the_server = asked(&mut client).await;
    answer_about_the_files(&mut client, "revert").await.unwrap();
    assert!(
        Command::new("kill")
            .arg(server.to_string())
            .status()
            .unwrap()
            .success()
    );
    wait_until("the server to end", || !process_is_alive(server));
    let after_the_end_of_the_server = question_about_the_files(&mut client).await;
    stage.write_project_config(LONGER_GATE);
    let after_the_look = question_about_the_files(&mut client).await;

    assert!(
        beside_the_server
            .question
            .contains("worked: a command of the project in task web/1."),
        "{}",
        beside_the_server.question
    );
    assert_eq!(after_the_end_of_the_server, None);
    assert_eq!(after_the_look, None);
    assert_eq!(
        names_of(&stage.events()).last().unwrap(),
        "settings_changed"
    );
}

#[tokio::test]
async fn change_is_found_by_the_clock_while_the_turn_is_silent() {
    let (stage, _client) = stage_with_a_turn_that_lasts_until_a_file(PLAN).await;

    stage.write_project_config(LONGER_GATE);

    wait_until("the look at the files", || {
        !events_named(&stage.events(), "unaccepted_files_found").is_empty()
    });
    assert!(events_named(&stage.events(), "turn_ended").is_empty());
    let_the_turn_end(&stage);
    stage.events_with(1, "turn_ended");
}

#[tokio::test]
async fn change_is_found_before_the_events_of_the_report_that_follows_it() {
    let (stage, _client) = stage_with_a_turn_that_lasts_until_a_file(PLAN).await;

    stage.write_project_config(LONGER_GATE);
    let_the_turn_end(&stage);
    stage.events_with(1, "turn_ended");

    let names = names_of(&stage.events());
    let position_of = |name: &str| names.iter().position(|named| named == name).unwrap();
    assert!(
        position_of("unaccepted_files_found") < position_of("turn_ended"),
        "{names:#?}"
    );
}

#[tokio::test]
async fn change_made_during_a_readiness_check_is_found_before_its_next_event() {
    let stage = ReadinessStage::new();
    stage.describe_the_gate(&["hold gate"]);
    let mut client = client_with_the_project(&stage.tasks).await;
    soon(client.check_project(PROJECT)).await.unwrap();
    stage.wait_for_the_note("hold gate");

    stage.tasks.write_project_config(LONGER_GATE);
    stage.release("gate");
    stage.wait_for(1, "readiness_finished");

    let events = stage.tasks.events();
    let names = names_of(&events);
    let position_of = |name: &str| names.iter().position(|named| named == name).unwrap();
    assert!(
        position_of("unaccepted_files_found") < position_of("check_command_finished"),
        "{names:#?}"
    );
    assert_eq!(
        events_named(&events, "unaccepted_files_found")[0]
            .occurrence
            .kind,
        EventKind::UnacceptedFilesFound {
            files: vec![CONFIG_OF_THE_PROJECT.to_owned()],
            at_work: vec!["the readiness check of project `web`".to_owned()],
        }
    );
}

#[tokio::test]
async fn change_made_right_before_the_stop_is_found() {
    let (mut stage, _client) = stage_with_a_turn_that_lasts_until_a_file(PLAN).await;

    stage.write_project_config(LONGER_GATE);
    stage.stop_daemon();

    assert_eq!(
        events_named(&stage.events(), "unaccepted_files_found").len(),
        1
    );
}

#[tokio::test]
async fn change_made_right_before_the_stop_with_nobody_at_work_is_accepted() {
    let mut stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "single_turn");
    let _client = client_with_the_project(&stage).await;

    stage.write_project_config(LONGER_GATE);
    stage.stop_daemon();

    assert_eq!(
        names_of(&stage.events()).last().unwrap(),
        "settings_changed"
    );
    assert_eq!(stage.stage.uncommitted_changes_of_data(), "");
}

#[tokio::test]
async fn long_difference_is_cut_and_git_shows_the_rest() {
    let (living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let lines: String = (1..=300).map(|number| format!("# {number}\n")).collect();
    living.write(CONFIG_OF_THE_PROJECT, &lines);

    let question = asked(&mut client).await;

    let shown = output_lines(&question);
    let [.., last_shown, left_out, command] = shown[..] else {
        panic!("{shown:#?}");
    };
    assert_eq!(shown.len(), 203);
    assert_eq!(last_shown, "+# 198");
    assert_eq!(left_out, "102 more lines");
    assert!(printed_by_the_shown(command).ends_with("+# 299\n+# 300\n"));
}

#[tokio::test]
async fn change_of_a_file_too_large_to_show_can_be_seen_in_git() {
    let (living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let lines: String = (1..=200_000)
        .map(|number| format!("# {number}\n"))
        .collect();
    living.write("notes.md", &lines);

    let question = asked(&mut client).await;

    let shown = output_lines(&question);
    let [summary, command] = shown[..] else {
        panic!("{shown:#?}");
    };
    assert!(
        summary.starts_with("added notes.md: it is a file larger than 1 MiB with sha256 "),
        "{summary}"
    );
    assert!(printed_by_the_shown(command).ends_with("+# 199999\n+# 200000\n"));
}

#[tokio::test]
async fn codes_for_the_terminal_do_not_reach_the_human() {
    let (living, mut client) = StageWithALivingAgent::between_its_turns().await;
    living.write(CONFIG_OF_THE_PROJECT, "# \u{1b}[2Jhidden\n");

    let question = asked(&mut client).await;

    assert_eq!(
        output_lines(&question).last().unwrap(),
        &"+# \\u{1b}[2Jhidden"
    );
}

#[tokio::test]
async fn answer_is_taken_only_about_the_files_as_they_were_shown() {
    let (living, mut client) = StageWithALivingAgent::between_its_turns().await;
    living.write(CONFIG_OF_THE_PROJECT, "# shown\n");
    let shown = asked(&mut client).await.number;

    living.write(CONFIG_OF_THE_PROJECT, "# changed after that\n");
    let about_another_text = refusal_of(answered(&mut client, shown, accept()).await);
    living.write(CONFIG_OF_THE_PROJECT, "# shown\n");
    let about_the_returned_text = refusal_of(answered(&mut client, shown, accept()).await);
    let shown_again = asked(&mut client).await.number;
    let about_the_text_shown_again = answered(&mut client, shown_again, accept()).await.unwrap();

    assert!(
        about_another_text.starts_with(&format!("the settings: item {shown} is not open, item "))
            && about_another_text
                .ends_with(" is: look at what was found with `artel attention list`"),
        "{about_another_text}"
    );
    assert_eq!(
        about_the_returned_text,
        format!(
            "the settings: item {shown} was not shown since the files changed last: \
             look at what was found with `artel attention list`"
        )
    );
    assert_eq!(shown_again, shown);
    assert_eq!(about_the_text_shown_again, AnsweredAttention::Recorded);
    assert_eq!(living.events_named("unaccepted_files_found").len(), 1);
}

#[tokio::test]
async fn files_that_came_back_by_themselves_close_the_question_without_a_choice() {
    let (living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let revision = living.stage.stage.data_revision();
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    let shown = asked(&mut client).await.number;

    fs::remove_file(
        living
            .stage
            .stage
            .data_directory()
            .join(CONFIG_OF_THE_PROJECT),
    )
    .unwrap();
    let refusal = refusal_of(answered(&mut client, shown, accept()).await);

    assert_eq!(
        refusal,
        "the settings: there is no open item in the attention queue"
    );
    let decided = living.stage.events().pop().unwrap();
    assert_eq!(
        decided.occurrence.kind,
        EventKind::UnacceptedFilesDecided {
            choice: None,
            revision_before: revision.clone(),
            revision_after: revision,
            rejected: None,
        }
    );
    assert_eq!(decided.body, None);
    assert_eq!(question_about_the_files(&mut client).await, None);
}

#[tokio::test]
async fn shared_config_that_cannot_be_served_is_not_accepted_and_the_question_stays() {
    let (living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let accepted_config = living.stage.stage.shared_config();
    let moved = format!("data_dir = {:?}\n", living.stage.root().join("other-data"));

    for (text, reason) in [
        ("data_dir = [broken", "config.toml"),
        (moved.as_str(), "restart arteld"),
    ] {
        fs::write(living.stage.stage.shared_config_file(), text).unwrap();
        let refusal = refusal_of(answer_about_the_files(&mut client, "accept").await);
        assert!(refusal.contains(reason), "{refusal}");
        assert!(question_about_the_files(&mut client).await.is_some());
        assert_eq!(soon(client.list_projects()).await.unwrap().len(), 1);
    }
    answer_about_the_files(&mut client, "revert").await.unwrap();

    assert_eq!(living.stage.stage.shared_config(), accepted_config);
    assert_eq!(living.events_named("unaccepted_files_found").len(), 1);
}

#[tokio::test]
async fn project_is_not_written_over_a_change_of_the_shared_config_that_waits() {
    let (living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let repository = living.stage.stage.repository("docs-repository");
    living.add_to_the_shared_config("# waits\n");
    let changed_config = living.stage.stage.shared_config();

    let refusal = refusal_of(soon(client.add_project("docs", &repository)).await);
    let config_after_the_refusal = living.stage.stage.shared_config();
    accept_the_changed_files(&mut client).await;
    soon(client.add_project("docs", &repository)).await.unwrap();

    assert_eq!(
        refusal,
        "the shared config changed and the change waits for your answer: \
         look at it with `artel attention list`"
    );
    assert_eq!(config_after_the_refusal, changed_config);
    assert!(living.stage.stage.shared_config().contains("# waits\n"));
}

#[tokio::test]
async fn project_is_added_while_the_question_is_about_other_files() {
    let (living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let repository = living.stage.stage.repository("docs-repository");
    living.write(CONFIG_OF_THE_PROJECT, LONGER_GATE);
    let question_before = asked(&mut client).await;

    soon(client.add_project("docs", &repository)).await.unwrap();
    let question_after = asked(&mut client).await;

    assert_eq!(question_after, question_before);
    assert_eq!(
        names_of(&living.stage.events_of("docs")),
        ["project_registered", "settings_changed"]
    );
}

#[tokio::test]
async fn question_is_recorded_in_every_project_and_names_the_projects_that_wait() {
    let (living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let repository = living.stage.stage.repository("docs-repository");
    soon(client.add_project("docs", &repository)).await.unwrap();

    let mut questions = Vec::new();
    for path in [
        "projects/unknown/config.toml",
        "projects/docs/config.toml",
        CONFIG_OF_THE_PROJECT,
        "workflows/another.toml",
    ] {
        living.write(path, "# changed\n");
        questions.push(asked(&mut client).await.question);
    }
    answer_about_the_files(&mut client, "revert").await.unwrap();

    for (question, who_waits) in questions.iter().zip([
        "No registered project waits for the answer",
        "Project `docs` waits for the answer",
        "Projects `docs`, `web` wait for the answer",
        "Every project waits for the answer",
    ]) {
        assert!(question.contains(who_waits), "{question}");
    }
    for project in ["docs", PROJECT] {
        let names = names_of(&living.stage.events_of(project));
        assert_eq!(
            names[names.len() - 2..],
            ["unaccepted_files_found", "unaccepted_files_decided"],
            "{project}"
        );
    }
}

#[tokio::test]
async fn only_an_option_of_the_open_question_is_an_answer() {
    let (living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let nothing_is_asked = refusal_of(answered(&mut client, 1, accept()).await);
    living.add_to_the_shared_config("# waits\n");
    let item = asked(&mut client).await.number;

    let unknown_option =
        refusal_of(answered(&mut client, item, ChosenAnswer::Option("seen".to_owned())).await);
    let in_words =
        refusal_of(answered(&mut client, item, ChosenAnswer::Text("accept".to_owned())).await);

    assert_eq!(
        nothing_is_asked,
        "the settings: there is no open item in the attention queue"
    );
    assert_eq!(
        unknown_option,
        format!("the settings: item {item} has no option `seen`")
    );
    assert_eq!(
        in_words,
        format!("the settings: item {item} takes one of its options, not an answer in words")
    );
    let [found] = &living.events_named("unaccepted_files_found")[..] else {
        panic!("the question is recorded once");
    };
    assert_eq!(
        found.occurrence.kind,
        EventKind::UnacceptedFilesFound {
            files: vec![living.name_of_the_shared_config()],
            at_work: vec![format!("agent `scripted` of task {}", living.task)],
        }
    );
    assert_eq!(living.events_named("unaccepted_files_decided").len(), 0);
}
