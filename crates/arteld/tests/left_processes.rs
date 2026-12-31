mod daemon_stage;
mod killed_keeper;
mod left_process;
mod living_agent;
mod shell_session;
mod task_client;
mod task_stage;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use artel_core::daemon_record::{KeeperNote, LostKeeperNotes};
use artel_proto::{
    AnsweredAttention, AttentionReason, AttentionSubject, ChoiceAboutProcesses, ChosenAnswer,
    ClientError, EventKind, ListedAttention, OperatorClient,
};
use daemon_stage::{Place, raw_connection::REFUSED};
use killed_keeper::{has_ended, keeper_notes_of, kill, kill_the_keeper, only_note_on};
use left_process::LeftProcess;
use living_agent::{
    AGENT_AT_WORK, STEP_THE_HUMAN_APPROVES, StageWithALivingAgent, asked, options_of,
};
use serde_json::json;
use shell_session::ShellInItsOwnSession;
use task_client::{
    accept_the_changed_files, answer_about_the_processes, client_after_a_restart,
    client_with_the_project, created_task, question_about_the_files, question_about_the_processes,
    refusal_of, soon,
};
use task_stage::{PROJECT, SCRIPTED_AGENT, TASK_TITLE, TaskStage, events_named, wait_until};

const BY_THE_AGENT: &str = "by-the-agent";
const BY_THE_GATE: &str = "by-the-gate";

const WHO_WAS_KILLED: &str = "The keeper of agent `scripted` of task web/1 was killed. ";
const ARE_THEY_ENDED: &str =
    "The processes below may have been left by them. Do you want to end these processes?";
const NOBODY_IS_LEFT: &str = "No process that they may have left is running. Do you want to go on?";

const ANOTHER_TEMPLATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature another way."
approve = true
"#;

const STEP_WHOSE_GATE_LEAVES_A_PROCESS: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["leave-a-process by-the-gate"]
base_gate = false
approve = true
"#;

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const SETUP_THAT_LEAVES_A_PROCESS_A_SECOND_BEFORE_THE_AGENT: &str =
    "[worktree]\nsetup = [\"leave-a-process before-the-agent\", \"sleep 1\"]\n";

const STEP_OF_THE_REVIEWER: &str = r#"
[[step]]
id = "review"
role = "review"
instruction = "Review the feature."
approve = true
"#;

const A_HUNDRED_PROCESSES_OF_THE_AGENT: &str = "\
for process in $(seq 100); do sleep 600 > /dev/null 2>&1 & done";

const NICED_PROCESS_OF_A_LIVING_TERMINAL: &str = r#"
(nice -n 19 sleep 600 & echo $! > "$HOME/niced.pid")
exec sleep 600
"#;

struct LostKeeper {
    left: LeftProcess,
    note: KeeperNote,
    living: StageWithALivingAgent,
}

impl LostKeeper {
    async fn while_arteld_works() -> (Self, OperatorClient) {
        let (living, client) =
            agent_that_leaves_a_process(stage_with_an_agent_that_leaves_processes()).await;
        let lost = Self::killed_on(living);
        lost.living.stage.events_with(1, "agent_keeper_lost");
        (lost, client)
    }

    async fn together_with_arteld() -> (Self, OperatorClient) {
        let (mut lost, _client) = Self::together_with_arteld_that_is_not_started_yet().await;
        let client = lost.living.started_again().await;
        (lost, client)
    }

    async fn together_with_arteld_that_is_not_started_yet() -> (Self, OperatorClient) {
        let (living, client) =
            agent_that_leaves_a_process(stage_with_an_agent_that_leaves_processes()).await;
        living.stage.suspend_daemon();
        let mut lost = Self::killed_on(living);
        lost.living.stage.kill_daemon();
        (lost, client)
    }

    fn killed_on(living: StageWithALivingAgent) -> Self {
        let left = LeftProcess::left_on(&living.stage.stage, BY_THE_AGENT);
        let note = only_note_on(&living.stage);
        kill_the_keeper(&note);
        wait_until("the end of the keeper", || has_ended(note.pid));
        Self { left, note, living }
    }

    fn stage(&self) -> &TaskStage {
        &self.living.stage
    }

    fn item(&self) -> u64 {
        LostKeeperNotes::found(vec![self.note.clone()], BTreeSet::new()).item()
    }

    fn assert_decided(&self, choice: ChoiceAboutProcesses, is_ended: impl Fn(&[u32]) -> bool) {
        let events = self.stage().events();
        let [decided] = events_named(&events, "left_processes_decided")[..] else {
            panic!("the human answered once");
        };
        let EventKind::LeftProcessesDecided {
            choice: recorded,
            ended,
        } = &decided.occurrence.kind
        else {
            panic!("not an answer about the processes");
        };
        assert_eq!(*recorded, choice);
        assert!(is_ended(ended), "{ended:?}");
        assert_eq!(keeper_notes_of(self.stage()).read().unwrap(), []);
    }
}

fn stage_with_an_agent_that_leaves_processes() -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "operator-channel");
    LeftProcess::write_the_programs(&stage.stage);
    stage
}

async fn agent_that_leaves_a_process(stage: TaskStage) -> (StageWithALivingAgent, OperatorClient) {
    let (living, client) =
        StageWithALivingAgent::on(stage, &LeftProcess::command_that_leaves(BY_THE_AGENT)).await;
    living.stage.events_with_attention(1, "approval");
    (living, client)
}

async fn task_whose_gate_left_a_process() -> (StageWithALivingAgent, OperatorClient, LeftProcess) {
    let stage = stage_with_an_agent_that_leaves_processes();
    stage.stage.write_program("commands-of-the-agent", "true");
    stage.write_workflow("feature", STEP_WHOSE_GATE_LEAVES_A_PROCESS);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "approval");
    let left = LeftProcess::left_on(&stage.stage, BY_THE_GATE);
    let keeper = only_note_on(&stage);
    soon(client.abandon_task(&task)).await.unwrap();
    wait_until("the end of the agent", || has_ended(keeper.pid));
    let _no_look_remembers_the_agent = soon(client.list_attention()).await.unwrap();
    (StageWithALivingAgent { stage, task }, client, left)
}

async fn asked_about_the_processes(client: &mut OperatorClient) -> ListedAttention {
    question_about_the_processes(client)
        .await
        .expect("arteld asks about the processes of an agent")
}

async fn answer_to(
    client: &mut OperatorClient,
    attention: u64,
    answer: ChosenAnswer,
) -> Result<AnsweredAttention, ClientError> {
    soon(client.answer_attention(AttentionSubject::Processes, attention, answer)).await
}

fn option(id: &str) -> ChosenAnswer {
    ChosenAnswer::Option(id.to_owned())
}

fn assert_shown_only(question: &ListedAttention, left: &[&LeftProcess]) {
    let output = question.output.as_deref().unwrap_or_default();
    let shown: Vec<&str> = output.lines().collect();
    assert_eq!(shown.len(), left.len(), "{output}");
    for process in left {
        let line = format!("process {} (", process.pid);
        assert!(
            shown.iter().any(|shown| shown.starts_with(&line)),
            "{output}"
        );
    }
}

fn names_the_unknown(question: &ListedAttention, process: &LeftProcess) -> bool {
    question
        .question
        .contains(&format!("unknown process {} (", process.pid))
}

fn names_the_agent(question: &ListedAttention) -> bool {
    question.question.contains(AGENT_AT_WORK)
}

fn not_shown(attention: u64) -> String {
    format!(
        "the processes: item {attention} was not shown since the processes changed last: \
         look at what was found with `artel attention list`"
    )
}

#[tokio::test]
async fn human_ends_the_left_processes_and_the_work_goes_on() {
    let _place = Place::on_its_own();
    let (lost, mut client) = LostKeeper::while_arteld_works().await;

    let question = asked_about_the_processes(&mut client).await;
    let waited = soon(client.show_task(&lost.living.task)).await.unwrap();
    let refused = refusal_of(soon(client.create_task(PROJECT, "feature", TASK_TITLE, None)).await);
    let left_before_the_answer = lost.left.runs();
    let answered = answer_about_the_processes(&mut client, "end")
        .await
        .unwrap();

    assert_eq!(question.number, lost.item());
    assert_eq!(question.reason, AttentionReason::AgentKeeperLost);
    assert_eq!(
        question.question,
        format!("{WHO_WAS_KILLED}Project `web` waits for the answer. {ARE_THEY_ENDED}")
    );
    assert_eq!(options_of(&question), ["end", "leave"]);
    assert_shown_only(&question, &[&lost.left]);
    assert!(waited.waits_for_an_answer_about_processes);
    assert_eq!(
        refused,
        "project `web` starts no new work until you answer about the processes of an agent \
         whose keeper was killed: look at them with `artel attention list`"
    );
    assert!(left_before_the_answer);
    assert_eq!(answered, AnsweredAttention::Recorded);
    wait_until("the end of the left processes", || {
        lost.left.has_ended_with_its_child()
    });
    lost.assert_decided(ChoiceAboutProcesses::End, |ended| {
        BTreeSet::from_iter(ended) == BTreeSet::from([&lost.left.pid, &lost.left.child])
    });
    assert_eq!(question_about_the_processes(&mut client).await, None);
    let shown = soon(client.show_task(&lost.living.task)).await.unwrap();
    assert!(!shown.waits_for_an_answer_about_processes);
    created_task(&mut client, "feature").await;
}

#[tokio::test]
async fn process_the_human_leaves_goes_on_and_is_named_beside_a_later_change() {
    let _place = Place::on_its_own();
    let (lost, mut client) = LostKeeper::while_arteld_works().await;

    answer_about_the_processes(&mut client, "leave")
        .await
        .unwrap();
    let asked_again = question_about_the_processes(&mut client).await;
    let _no_look_remembers_the_agent = soon(client.list_attention()).await.unwrap();
    lost.stage().write_workflow("feature", ANOTHER_TEMPLATE);
    let about_the_files = asked(&mut client).await;

    assert!(lost.left.runs());
    lost.assert_decided(ChoiceAboutProcesses::Leave, <[u32]>::is_empty);
    assert_eq!(asked_again, None);
    assert!(
        names_the_unknown(&about_the_files, &lost.left) && !names_the_agent(&about_the_files),
        "{}",
        about_the_files.question
    );
}

#[tokio::test]
async fn human_only_goes_on_when_the_agent_left_nobody() {
    let _place = Place::on_its_own();
    let (lost, mut client) = LostKeeper::while_arteld_works().await;
    lost.left.end();

    let question = asked_about_the_processes(&mut client).await;
    let refused = refusal_of(answer_to(&mut client, question.number, option("end")).await);
    answer_about_the_processes(&mut client, "continue")
        .await
        .unwrap();

    assert_eq!(
        question.question,
        format!("{WHO_WAS_KILLED}Project `web` waits for the answer. {NOBODY_IS_LEFT}")
    );
    assert_eq!(options_of(&question), ["continue"]);
    assert_eq!(question.output, None);
    assert_eq!(
        refused,
        format!(
            "the processes: item {} has no option `end`",
            question.number
        )
    );
    lost.assert_decided(ChoiceAboutProcesses::Continue, <[u32]>::is_empty);
    assert_eq!(question_about_the_processes(&mut client).await, None);
}

#[tokio::test]
async fn answer_is_taken_only_about_the_processes_that_were_shown() {
    let _place = Place::on_its_own();
    let (lost, mut client) = LostKeeper::while_arteld_works().await;
    let item = lost.item();

    let not_looked_at = refusal_of(answer_to(&mut client, item, option("end")).await);
    asked_about_the_processes(&mut client).await;
    let another_item = refusal_of(answer_to(&mut client, item + 1, option("end")).await);
    let in_words =
        refusal_of(answer_to(&mut client, item, ChosenAnswer::Text("End it".to_owned())).await);
    let nobody_is_left = refusal_of(answer_to(&mut client, item, option("continue")).await);
    lost.left
        .perform(&LeftProcess::command_that_leaves("one-more"));
    let one_more = LeftProcess::left_on(&lost.stage().stage, "one-more");
    let beside_a_new_process = loop {
        let answered = answer_to(&mut client, item, option("continue")).await;
        let refusal = refusal_of(answered);
        if refusal == not_shown(item) {
            break refusal;
        }
        assert_eq!(refusal, nobody_is_left);
    };
    let ended_unseen = refusal_of(answer_to(&mut client, item, option("end")).await);
    let shown_now = asked_about_the_processes(&mut client).await;
    let answered = answer_to(&mut client, item, option("end")).await.unwrap();

    assert_eq!(not_looked_at, not_shown(item));
    assert_eq!(
        another_item,
        format!(
            "the processes: item {} is not open, item {item} is: \
             look at what was found with `artel attention list`",
            item + 1
        )
    );
    assert_eq!(
        in_words,
        format!("the processes: item {item} takes one of its options, not an answer in words")
    );
    assert_eq!(
        nobody_is_left,
        format!("the processes: item {item} has no option `continue`")
    );
    assert_eq!(beside_a_new_process, not_shown(item));
    assert_eq!(ended_unseen, not_shown(item));
    assert_shown_only(&shown_now, &[&lost.left, &one_more]);
    assert_eq!(answered, AnsweredAttention::Recorded);
    wait_until("the end of the left processes", || {
        lost.left.has_ended_with_its_child() && one_more.has_ended_with_its_child()
    });
}

#[tokio::test]
async fn agent_is_started_again_only_after_the_answer() {
    let _place = Place::on_its_own();
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "command-in-its-own-group");
    stage.write_workflow("feature", ONE_STEP);
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;
    let pid_file = stage.copy_directory().join("command.pid");
    wait_until("the command of the agent", || pid_file.exists());
    let note = only_note_on(&stage);

    kill_the_keeper(&note);
    stage.events_with(1, "turn_interrupted");
    asked_about_the_processes(&mut client).await;
    let noted_before_the_answer = keeper_notes_of(&stage).read().unwrap();
    let started_before_the_answer = events_named(&stage.events(), "agent_started").len();
    answer_about_the_processes(&mut client, "continue")
        .await
        .unwrap();
    stage.events_with(2, "turn_started");

    assert_eq!(noted_before_the_answer, [note]);
    assert_eq!(started_before_the_answer, 1);
}

#[tokio::test]
async fn only_those_the_killed_agent_could_leave_are_shown() {
    let _place = Place::on_its_own();
    let stage = TaskStage::with_agents(
        env!("CARGO_BIN_EXE_arteld"),
        &[
            (SCRIPTED_AGENT, "operator-channel"),
            ("reviewer", "operator-channel"),
        ],
        &format!("implement = [{SCRIPTED_AGENT:?}]\nreview = [\"reviewer\"]"),
    );
    LeftProcess::write_the_programs(&stage.stage);
    stage.write_workflow("review", STEP_OF_THE_REVIEWER);
    stage.write_project_config(SETUP_THAT_LEAVES_A_PROCESS_A_SECOND_BEFORE_THE_AGENT);
    let mut terminal = ShellInItsOwnSession::running(
        &stage,
        Path::new(env!("CARGO_BIN_EXE_arteld")),
        NICED_PROCESS_OF_A_LIVING_TERMINAL,
    );
    let (living, mut client) = agent_that_leaves_a_process(stage).await;
    let older = LeftProcess::left_on(&living.stage.stage, "before-the-agent");
    let note = only_note_on(&living.stage);
    living.stage.write_project_config("");
    accept_the_changed_files(&mut client).await;
    living.stage.stage.write_program(
        "commands-of-the-agent",
        &LeftProcess::command_that_leaves("by-the-neighbour"),
    );
    created_task(&mut client, "review").await;
    living.stage.events_with_attention(2, "approval");
    let of_a_living_agent = LeftProcess::left_on(&living.stage.stage, "by-the-neighbour");
    let left = LeftProcess::left_on(&living.stage.stage, BY_THE_AGENT);

    kill_the_keeper(&note);
    living.stage.events_with(1, "agent_keeper_lost");
    let question = asked_about_the_processes(&mut client).await;
    living.stage.write_workflow("feature", ANOTHER_TEMPLATE);
    let about_the_files = asked(&mut client).await;

    assert_shown_only(&question, &[&left]);
    assert!(
        names_the_unknown(&about_the_files, &left)
            && names_the_unknown(&about_the_files, &older)
            && !names_the_unknown(&about_the_files, &of_a_living_agent),
        "{}",
        about_the_files.question
    );
    let niced = pid_written_in(&living.stage.stage.home_directory().join("niced.pid"));
    assert!(
        !about_the_files.question.contains(&niced.to_string()),
        "{}",
        about_the_files.question
    );
    assert!(!has_ended(niced) && !terminal.has_ended());
    kill(niced);
}

#[tokio::test]
async fn edit_made_before_the_answer_waits_for_the_human_with_the_name_of_the_agent() {
    let _place = Place::on_its_own();
    let (lost, mut client) = LostKeeper::while_arteld_works().await;
    lost.left.end();
    asked_about_the_processes(&mut client).await;
    let _no_look_remembers_the_left_process = soon(client.list_attention()).await.unwrap();

    lost.stage().write_workflow("feature", ANOTHER_TEMPLATE);
    let answered = answer_to(&mut client, lost.item(), option("continue")).await;
    let about_the_files = asked(&mut client).await;

    assert_eq!(answered.unwrap(), AnsweredAttention::Recorded);
    assert!(
        names_the_agent(&about_the_files),
        "{}",
        about_the_files.question
    );
}

#[tokio::test]
async fn keeper_killed_together_with_arteld_is_asked_about_at_every_start_until_the_answer() {
    let _place = Place::on_its_own();
    let (mut lost, mut client) = LostKeeper::together_with_arteld().await;
    let at_the_first_start = asked_about_the_processes(&mut client).await;
    lost.living.stage.stop_daemon();
    let mut client = lost.living.started_again().await;

    let at_the_second_start = asked_about_the_processes(&mut client).await;
    answer_about_the_processes(&mut client, "end")
        .await
        .unwrap();
    lost.living.stage.stop_daemon();
    let mut client = lost.living.started_again().await;

    assert_shown_only(&at_the_first_start, &[&lost.left]);
    assert_eq!(at_the_second_start, at_the_first_start);
    assert_eq!(
        events_named(&lost.stage().events(), "agent_keeper_lost").len(),
        1
    );
    assert!(lost.left.has_ended_with_its_child());
    lost.assert_decided(ChoiceAboutProcesses::End, |ended| {
        BTreeSet::from_iter(ended) == BTreeSet::from([&lost.left.pid, &lost.left.child])
    });
    assert_eq!(question_about_the_processes(&mut client).await, None);
    assert_eq!(question_about_the_files(&mut client).await, None);
}

#[tokio::test]
async fn edit_beside_a_process_the_gate_left_waits_while_arteld_works() {
    let _place = Place::on_its_own();
    let (living, mut client, left) = task_whose_gate_left_a_process().await;

    living.stage.write_workflow("feature", ANOTHER_TEMPLATE);
    let question = asked(&mut client).await;

    assert!(
        names_the_unknown(&question, &left) && !names_the_agent(&question),
        "{}",
        question.question
    );
    assert_eq!(question_about_the_processes(&mut client).await, None);
}

#[tokio::test]
async fn edit_waits_when_the_process_the_gate_left_ended_right_after_it() {
    let _place = Place::on_its_own();
    let (living, mut client, left) = task_whose_gate_left_a_process().await;

    living.stage.write_workflow("feature", ANOTHER_TEMPLATE);
    left.end();
    let question = asked(&mut client).await;

    assert!(names_the_unknown(&question, &left), "{}", question.question);
}

#[tokio::test]
async fn edit_is_taken_at_once_after_the_end_of_the_process_the_gate_left() {
    let _place = Place::on_its_own();
    let (living, mut client, left) = task_whose_gate_left_a_process().await;
    left.end();
    let _no_look_remembers_the_left_process = soon(client.list_attention()).await.unwrap();

    living.stage.write_workflow("feature", ANOTHER_TEMPLATE);

    assert_eq!(question_about_the_files(&mut client).await, None);
}

#[tokio::test]
async fn edit_beside_a_process_the_gate_left_waits_after_a_clean_stop() {
    let _place = Place::on_its_own();
    let (mut living, _client, left) = task_whose_gate_left_a_process().await;
    living.stage.stop_daemon();
    let runs_after_the_stop = left.runs();
    left.end();
    living.stage.write_workflow("feature", ANOTHER_TEMPLATE);

    let mut client = living.started_again().await;
    let question = asked(&mut client).await;

    assert!(runs_after_the_stop);
    assert!(
        names_the_unknown(&question, &left) && !names_the_agent(&question),
        "{}",
        question.question
    );
    let events = living.stage.events();
    assert_eq!(events_named(&events, "daemon_stopped").len(), 1);
    assert_eq!(events_named(&events, "unknown_processes_found").len(), 1);
}

#[tokio::test]
async fn edit_beside_a_process_that_appeared_after_a_clean_stop_waits_at_the_start() {
    let _place = Place::on_its_own();
    let mut stage = stage_with_an_agent_that_leaves_processes();
    stage.write_workflow("feature", ONE_STEP);
    client_with_the_project(&stage).await;
    stage.stop_daemon();
    let left = LeftProcess::left_by_somebody_as_nice_as_can_be(&stage.stage);
    stage.write_workflow("feature", ANOTHER_TEMPLATE);
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;

    let question = asked(&mut client).await;

    assert!(names_the_unknown(&question, &left), "{}", question.question);
}

#[tokio::test]
async fn processes_that_end_with_their_agent_are_not_unknown_to_arteld() {
    let _place = Place::on_its_own();
    let stage = stage_with_an_agent_that_leaves_processes();
    let (mut living, _client) =
        StageWithALivingAgent::on(stage, A_HUNDRED_PROCESSES_OF_THE_AGENT).await;
    living.stage.events_with_attention(1, "approval");
    let keeper = only_note_on(&living.stage);

    living.stage.stop_daemon();

    assert!(has_ended(keeper.pid));
    let events = living.stage.events();
    assert_eq!(events_named(&events, "daemon_stopped").len(), 1);
    assert_eq!(events_named(&events, "unknown_processes_found").len(), 0);
}

#[tokio::test]
async fn question_outlives_the_project_and_its_journal_and_holds_the_project_added_again() {
    let _place = Place::on_its_own();
    let (lost, mut client) = LostKeeper::while_arteld_works().await;
    let journal = lost
        .stage()
        .stage
        .data_directory()
        .join("projects/web/journal");

    lost.living.leave_the_project_out_of_the_shared_config();
    accept_the_changed_files(&mut client).await;
    let without_the_project = asked_about_the_processes(&mut client).await;
    fs::remove_dir_all(journal).unwrap();
    lost.stage().write_workflow("feature", ANOTHER_TEMPLATE);
    soon(client.add_project(PROJECT, &lost.stage().repository()))
        .await
        .unwrap();
    let about_the_files = asked(&mut client).await;
    accept_the_changed_files(&mut client).await;
    let refused = refusal_of(soon(client.create_task(PROJECT, "feature", TASK_TITLE, None)).await);
    answer_about_the_processes(&mut client, "end")
        .await
        .unwrap();

    assert_shown_only(&without_the_project, &[&lost.left]);
    assert!(
        names_the_agent(&about_the_files),
        "{}",
        about_the_files.question
    );
    assert!(
        refused.contains("until you answer about the processes of an agent"),
        "{refused}"
    );
    wait_until("the end of the left processes", || {
        lost.left.has_ended_with_its_child()
    });
    assert_eq!(keeper_notes_of(lost.stage()).read().unwrap(), []);
    created_task(&mut client, "feature").await;
}

#[tokio::test]
async fn spoiled_note_holds_every_project_and_is_put_aside_after_the_answer() {
    let _place = Place::on_its_own();
    let mut stage = stage_with_an_agent_that_leaves_processes();
    stage.stage.write_program("commands-of-the-agent", "true");
    stage.write_workflow("feature", STEP_THE_HUMAN_APPROVES);
    client_with_the_project(&stage).await;
    stage.stop_daemon();
    let spoiled = keeper_notes_of(&stage).directory().join("4242-spoiled");
    daemon_stage::write(&spoiled, "{");
    stage.write_workflow("feature", ANOTHER_TEMPLATE);
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;

    let about_the_files = asked(&mut client).await;
    accept_the_changed_files(&mut client).await;
    let question = asked_about_the_processes(&mut client).await;
    let refused = refusal_of(soon(client.create_task(PROJECT, "feature", TASK_TITLE, None)).await);
    answer_about_the_processes(&mut client, "continue")
        .await
        .unwrap();
    created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "approval");
    stage.stop_daemon();
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;

    assert!(
        about_the_files
            .question
            .contains("somebody an unreadable note of a keeper tells about"),
        "{}",
        about_the_files.question
    );
    assert_eq!(
        question.question,
        format!(
            "arteld cannot read who was kept by the notes `4242-spoiled`. \
             Every project waits for the answer. {NOBODY_IS_LEFT}"
        )
    );
    assert!(
        refused.contains("until you answer about the processes of an agent"),
        "{refused}"
    );
    assert!(!spoiled.exists());
    assert_eq!(question_about_the_processes(&mut client).await, None);
}

#[tokio::test]
async fn removed_note_takes_the_question_away_but_the_left_process_gets_no_force() {
    let _place = Place::on_its_own();
    let (mut lost, _client) = LostKeeper::together_with_arteld_that_is_not_started_yet().await;
    keeper_notes_of(lost.stage()).remove(&lost.note).unwrap();
    let mut client = lost.living.started_again().await;

    let about_the_processes = question_about_the_processes(&mut client).await;
    let refused = lost.left.error_answered_by_arteld(&lost.stage().stage);
    lost.stage().write_workflow("feature", ANOTHER_TEMPLATE);
    let about_the_files = asked(&mut client).await;

    assert_eq!(about_the_processes, None);
    assert_eq!(refused["code"], json!(REFUSED));
    assert!(lost.left.runs());
    assert!(
        names_the_unknown(&about_the_files, &lost.left),
        "{}",
        about_the_files.question
    );
}

fn pid_written_in(file: &Path) -> u32 {
    wait_until("the start of the process", || {
        fs::read_to_string(file).is_ok_and(|written| written.ends_with('\n'))
    });
    fs::read_to_string(file).unwrap().trim().parse().unwrap()
}
