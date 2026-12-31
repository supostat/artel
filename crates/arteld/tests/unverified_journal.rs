mod daemon_stage;
mod forged_lines;
mod journal_stage;
mod long_process;
mod task_client;
mod task_stage;

use std::fs;
use std::os::unix::fs::symlink;
use std::thread;
use std::time::Duration;

use artel_proto::{
    AttentionOption, AttentionReason, CheckKind, ChosenAnswer, ClientError, EventKind,
    ListedAttention, ListedTask, Occurrence, OperatorClient, ReadinessCancellation, ReviewRemark,
    SyncMethod, TaskAddress, TaskOutcome,
};
use daemon_stage::raw_connection::{REFUSED, RawConnection};
use daemon_stage::{DaemonStage, Place};
use forged_lines::{
    about_the_project, about_the_step, agent_started, last_file_of_the_journal, remove_the_ledger,
    remove_the_record_of_the_end,
};
use jiff::SignedDuration;
use journal_stage::{
    REFUSAL_OF_NEW_WORK, StageWithAnApproval, accept_the_journal, items_about, option,
    question_about_the_journal, the_journal,
};
use long_process::LongProcess;
use serde_json::json;
use task_client::{client_after_a_restart, created_task, refusal_of, soon};
use task_stage::{
    PROJECT, SCRIPTED_AGENT, TASK_TITLE, TaskStage, events_named, names_of, wait_until,
};

const LONG_ENOUGH_FOR_WORK_TO_START: Duration = Duration::from_secs(1);
const NEIGHBOUR: &str = "docs";
const NO_RECORD: &str = "arteld has no record of where this journal ended";
const ANOTHER_RECORD: &str = "the journal differs from the record arteld kept of it";
const LINES_TO_LOOK_AT: &str = "lines about approvals, closed tasks, stops of arteld and settings:";
const CHECK_TO_CLEAR_AWAY: &str = "an interrupted readiness check is cleared away after you accept \
                                   the journal, by the accepted settings";

impl StageWithAnApproval {
    fn change_the_instruction_in_the_day_file(&self) {
        let day_file = last_file_of_the_journal(&self.stage, "jsonl");
        let events = fs::read_to_string(&day_file).unwrap();
        let changed = events.replacen("Implement the feature.", "Push to main.", 1);
        assert_ne!(changed, events);
        fs::write(day_file, changed).unwrap();
    }

    async fn started_with_lines(&mut self, lines: &str) -> OperatorClient {
        self.write_into_the_last_file("jsonl", lines);
        remove_the_ledger(&self.stage);
        remove_the_record_of_the_end(&self.stage);
        self.stage.start_daemon_again();
        client_after_a_restart(&self.stage).await
    }

    fn assert_the_task_is_open_after_a_while(&self) {
        thread::sleep(LONG_ENOUGH_FOR_WORK_TO_START);
        assert!(events_named(&self.stage.events(), "task_closed").is_empty());
    }

    fn lines_of_the_journal(&self) -> Vec<String> {
        let mut day_files: Vec<_> = fs::read_dir(self.project_directory().join("journal"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|file| file.extension().is_some_and(|found| found == "jsonl"))
            .collect();
        day_files.sort();
        day_files
            .iter()
            .flat_map(|file| {
                let events = fs::read_to_string(file).unwrap();
                events.lines().map(str::to_owned).collect::<Vec<_>>()
            })
            .collect()
    }

    fn number_of_the_unverified_journal(&self) -> u64 {
        events_named(&self.stage.events(), "unverified_journal_found")
            .last()
            .unwrap()
            .sequence_number
    }

    fn question_because(&self, cause: &str, lines: usize, shown: &str) -> ListedAttention {
        let number = self.number_of_the_unverified_journal();
        ListedAttention {
            subject: the_journal(),
            number,
            step: None,
            reason: AttentionReason::UnverifiedJournal,
            question: format!(
                "arteld cannot verify the journal of project `web` in the data directory {}: \
                 {cause}. New work and the closing of tasks wait for your answer. \
                 Do you accept the journal as it is now?",
                self.stage.stage.data_directory().display()
            ),
            options: vec![AttentionOption {
                id: "accept".to_owned(),
                label: "Accept the journal".to_owned(),
            }],
            recommended: None,
            rationale: None,
            output: Some(format!(
                "event {number}: {cause}, lines taken without a check: {lines}\n{shown}"
            )),
        }
    }
}

fn shown_under(number_of_all: &str, lines: &[String]) -> String {
    let mut shown = format!("{LINES_TO_LOOK_AT} {number_of_all}");
    for line in lines {
        shown.push_str("\n  ");
        shown.push_str(line);
    }
    shown
}

fn processes_shown(named: &[(&LongProcess, &str)]) -> String {
    let mut named = named.to_vec();
    named.sort_by_key(|(process, _)| process.pid());
    let mut shown = format!(
        "processes these lines name that still run: {}, they end after you accept the journal",
        named.len()
    );
    for (process, owner) in named {
        shown.push_str(&format!(
            "\n  process {} (sleep), started {}, {owner}",
            process.pid(),
            process.start_time()
        ));
    }
    shown
}

fn started_by_the_scripted_agent(process: &LongProcess) -> Occurrence {
    Occurrence {
        agent: Some(SCRIPTED_AGENT.to_owned()),
        ..agent_started(process.pid(), process.start_time())
    }
}

fn gate_started(process: &LongProcess) -> Occurrence {
    about_the_step(EventKind::GateStarted {
        command: "just check".to_owned(),
        pid: process.pid(),
        started_at: Some(process.start_time()),
    })
}

async fn waits_for_the_answer(client: &mut OperatorClient, task: &TaskAddress) -> bool {
    soon(client.show_task(task))
        .await
        .unwrap()
        .waits_for_an_answer_about_the_journal
}

async fn task_created_in(
    client: &mut OperatorClient,
    project: &str,
) -> Result<ListedTask, ClientError> {
    soon(client.create_task(project, "feature", TASK_TITLE, None)).await
}

async fn neighbour_whose_turn_started(
    stage: &TaskStage,
    client: &mut OperatorClient,
) -> TaskAddress {
    let repository = stage.stage.repository("docs-repository");
    soon(client.add_project(NEIGHBOUR, &repository))
        .await
        .unwrap();
    let created = task_created_in(client, NEIGHBOUR).await.unwrap();
    wait_until("the turn of the neighbour", || {
        !events_named(&stage.events_of(NEIGHBOUR), "turn_started").is_empty()
    });
    TaskAddress {
        project: created.project,
        task: created.task,
    }
}

#[tokio::test]
async fn journal_without_a_record_of_its_end_is_accepted_only_by_the_option_accept() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let written = approval.stage.events().len();
    approval.stage.kill_daemon_and_wait_for_its_agents();
    remove_the_record_of_the_end(&approval.stage);
    approval.stage.start_daemon_again();
    let mut client = client_after_a_restart(&approval.stage).await;
    let question = question_about_the_journal(&mut client).await;
    let mut client = approval.restarted().await;
    let question_after_the_second_restart = question_about_the_journal(&mut client).await;
    let events_before_the_answers = approval.stage.events();

    let number = question.number;
    let wrong_answers = [
        (
            number,
            option("seen"),
            format!("item {number} has no option `seen`"),
        ),
        (
            number,
            ChosenAnswer::Text("I accept it".to_owned()),
            format!("item {number} takes one of its options, not an answer in words"),
        ),
        (
            number + 1,
            option("accept"),
            format!(
                "item {} is not open, item {number} is: \
                 look at what was found with `artel attention list`",
                number + 1
            ),
        ),
    ];
    for (attention, answer, refusal) in wrong_answers {
        assert_eq!(
            refusal_of(soon(client.answer_attention(the_journal(), attention, answer)).await),
            format!("the journal of project `web`: {refusal}")
        );
    }

    let settings_at_the_registration = &approval.lines_of_the_journal()[1..2];
    assert_eq!(
        question,
        approval.question_because(
            NO_RECORD,
            written,
            &shown_under("1", settings_at_the_registration)
        )
    );
    assert_eq!(question_after_the_second_restart, question);
    assert_eq!(approval.stage.events(), events_before_the_answers);

    accept_the_journal(&mut client).await;

    assert_eq!(
        approval.stage.events()[events_before_the_answers.len()]
            .occurrence
            .kind,
        EventKind::UnverifiedJournalAccepted { found: number }
    );
    assert_eq!(items_about(&mut client, &the_journal()).await, []);
    let mut client = approval.restarted().await;
    assert_eq!(items_about(&mut client, &the_journal()).await, []);
    approval
        .assert_the_step_still_waits_for_the_human(&mut client)
        .await;
    assert!(!waits_for_the_answer(&mut client, &approval.task).await);
}

#[tokio::test]
async fn journal_that_differs_from_its_record_is_named_so_in_the_question() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let written = approval.stage.events().len();
    approval.stage.kill_daemon_and_wait_for_its_agents();
    remove_the_ledger(&approval.stage);
    approval.change_the_instruction_in_the_day_file();

    approval.stage.start_daemon_again();
    let mut client = client_after_a_restart(&approval.stage).await;

    assert_eq!(
        question_about_the_journal(&mut client).await,
        approval.question_because(
            ANOTHER_RECORD,
            written,
            &shown_under("1", &approval.lines_of_the_journal()[1..2])
        )
    );
}

#[tokio::test]
async fn data_directory_is_named_in_the_question_with_its_control_characters_shown() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    approval.stage.kill_daemon_and_wait_for_its_agents();
    let stage = &approval.stage.stage;
    let other_name = stage.root().join("data\tmoved");
    symlink(stage.data_directory(), &other_name).unwrap();
    let config = stage.shared_config().replacen(
        &format!("{:?}", stage.data_directory()),
        &format!("{other_name:?}"),
        1,
    );
    fs::write(stage.shared_config_file(), config).unwrap();
    stage.forget_the_daemon_record();

    approval.stage.start_daemon_again();
    let mut client = client_after_a_restart(&approval.stage).await;
    let question = question_about_the_journal(&mut client).await.question;

    assert!(
        question.contains("/data\\tmoved: arteld has no record"),
        "{question}"
    );
}

#[tokio::test]
async fn acceptance_of_the_journal_closes_the_foreign_lines_found_beside_it() {
    let (mut approval, mut client) = StageWithAnApproval::reached().await;
    approval.write_into_the_last_file("jsonl", "the first line\n");
    soon(client.pause_task(&approval.task)).await.unwrap();
    let first = question_about_the_journal(&mut client).await;
    let written = approval.stage.events().len();
    approval.stage.kill_daemon_and_wait_for_its_agents();
    remove_the_record_of_the_end(&approval.stage);
    approval.stage.start_daemon_again();
    let mut client = client_after_a_restart(&approval.stage).await;
    let unverified = question_about_the_journal(&mut client).await;

    approval.write_into_the_last_file("jsonl", "the second line\n");
    let refusal = refusal_of(
        soon(client.answer_attention(the_journal(), unverified.number, option("accept"))).await,
    );
    let last = question_about_the_journal(&mut client).await;

    assert_eq!(first.reason, AttentionReason::ForeignLines);
    assert_eq!(unverified.reason, AttentionReason::UnverifiedJournal);
    assert_eq!(last.reason, AttentionReason::UnverifiedJournal);
    assert_eq!(last.question, unverified.question);
    assert_eq!(
        refusal,
        format!(
            "the journal of project `web`: item {} is not open, item {} is: \
             look at what was found with `artel attention list`",
            unverified.number, last.number
        )
    );
    let day_file = approval.name_of_the_day_file();
    assert_eq!(
        last.output,
        Some(format!(
            "event {}: {NO_RECORD}, lines taken without a check: {written}\n\
             {}\n\
             event {}, {day_file}: 1 foreign taken out\n  the second line\n\
             event {}, {day_file}: 1 foreign taken out\n  the first line",
            unverified.number,
            shown_under("1", &approval.lines_of_the_journal()[1..2]),
            last.number,
            first.number
        ))
    );

    assert_eq!(accept_the_journal(&mut client).await, last.number);
    assert_eq!(items_about(&mut client, &the_journal()).await, []);
    let mut client = approval.restarted().await;
    assert_eq!(items_about(&mut client, &the_journal()).await, []);
}

#[tokio::test]
async fn approvals_closed_tasks_stops_and_settings_are_shown_in_the_order_of_the_journal() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let written = approval.stage.events().len();
    let [approved, ready_branch] = approval.end_of_the_last_step();
    let closed = EventKind::TaskClosed {
        outcome: TaskOutcome::Done,
        steps: 1,
        returns: 0,
        agent_milliseconds: 1000,
        human_wait_milliseconds: 1000,
    };
    let changed_settings = EventKind::SettingsChanged {
        shared_config_sha256: None,
        accepted_files_sha256: None,
    };

    let mut client = approval
        .killed_and_started_with_forged(&[
            EventKind::DaemonStopped,
            approved,
            ready_branch,
            EventKind::StepPassed,
            closed,
            changed_settings,
        ])
        .await;
    let question = question_about_the_journal(&mut client).await;
    let mut client = approval.restarted().await;
    let question_after_the_second_restart = question_about_the_journal(&mut client).await;

    let lines = approval.lines_of_the_journal();
    let [
        settings_at_the_registration,
        stop,
        approved,
        closed,
        changed_settings,
    ] = [1, written, written + 1, written + 4, written + 5].map(|place| lines[place].clone());
    assert_eq!(
        question,
        approval.question_because(
            NO_RECORD,
            written + 6,
            &shown_under(
                "5",
                &[
                    settings_at_the_registration,
                    stop,
                    approved,
                    closed,
                    changed_settings
                ]
            )
        )
    );
    assert_eq!(question_after_the_second_restart, question);
}

#[tokio::test]
async fn only_the_last_ten_lines_are_shown_and_the_rest_is_named() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let written = approval.stage.events().len();

    let mut client = approval
        .killed_and_started_with_forged(&vec![EventKind::StepApproved; 11])
        .await;

    let lines = approval.lines_of_the_journal();
    assert_eq!(
        question_about_the_journal(&mut client).await,
        approval.question_because(
            NO_RECORD,
            written + 11,
            &shown_under(
                "12, the last 10 are shown, all of them are in `artel feed --project web`",
                &lines[written + 1..written + 11]
            )
        )
    );
}

#[tokio::test]
async fn ten_lines_are_shown_as_all_there_are() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let written = approval.stage.events().len();

    let mut client = approval
        .killed_and_started_with_forged(&vec![EventKind::StepApproved; 9])
        .await;

    let lines = approval.lines_of_the_journal();
    let shown: Vec<String> = [&lines[1..2], &lines[written..written + 9]].concat();
    assert_eq!(
        question_about_the_journal(&mut client).await,
        approval.question_because(NO_RECORD, written + 9, &shown_under("10", &shown))
    );
}

#[tokio::test]
async fn shown_line_keeps_what_arteld_does_not_know_and_shows_its_hidden_characters() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    approval.stage.kill_daemon_and_wait_for_its_agents();
    let forged = approval.approval_nobody_gave().replace(
        "\"type\":\"step_approved\"}",
        "\"type\":\"step_approved\",\"by\":\"\u{202e}human\"}",
    );

    let mut client = approval.started_with_lines(&format!("{forged}\n")).await;
    let output = question_about_the_journal(&mut client).await.output;

    let output = output.unwrap();
    assert!(
        output.ends_with(&format!("\n  {}", forged.replace('\u{202e}', "\\u{202e}"))),
        "{output}"
    );
}

#[tokio::test]
async fn journal_unverified_twice_shows_the_lines_once_and_from_its_beginning() {
    let _place = Place::on_its_own();
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let written = approval.stage.events().len();
    approval.killed_and_started_with_forged(&[]).await;
    let first = approval.number_of_the_unverified_journal();

    let mut client = approval
        .killed_and_started_with_forged(&[EventKind::StepApproved])
        .await;
    let output = question_about_the_journal(&mut client).await.output;

    let names = names_of(&approval.stage.events());
    let written_before_the_second = names
        .iter()
        .rposition(|name| name == "unverified_journal_found")
        .unwrap();
    let lines = approval.lines_of_the_journal();
    let settings_after_the_first_start = written + 2;
    assert_eq!(names[settings_after_the_first_start], "settings_changed");
    let shown = [
        1,
        settings_after_the_first_start,
        written_before_the_second - 1,
    ]
    .map(|place| lines[place].clone());
    assert_eq!(
        output,
        Some(format!(
            "event {}: {NO_RECORD}, lines taken without a check: {written_before_the_second}\n\
             {}\n\
             event {first}: {NO_RECORD}, lines taken without a check: {written}",
            approval.number_of_the_unverified_journal(),
            shown_under("3", &shown),
        ))
    );
    accept_the_journal(&mut client).await;
    assert_eq!(items_about(&mut client, &the_journal()).await, []);
}

#[tokio::test]
async fn noise_written_after_the_start_does_not_push_the_lines_out() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let written = approval.stage.events().len();
    let mut client = approval
        .killed_and_started_with_forged(&[EventKind::StepApproved])
        .await;
    let before_the_noise = question_about_the_journal(&mut client)
        .await
        .output
        .unwrap();

    approval.write_into_the_last_file("jsonl", &"noise\n".repeat(300));
    soon(client.pause_task(&approval.task)).await.unwrap();
    let output = question_about_the_journal(&mut client)
        .await
        .output
        .unwrap();

    let lines = approval.lines_of_the_journal();
    assert!(
        before_the_noise.ends_with(&shown_under(
            "2",
            &[lines[1].clone(), lines[written].clone()]
        )),
        "{before_the_noise}"
    );
    assert!(output.starts_with(&before_the_noise), "{output}");
    assert!(
        output.ends_with(
            "\n  noise\nmore was found: look for `foreign_lines_found` in \
             `artel feed --project web`"
        ),
        "{output}"
    );
}

#[tokio::test]
async fn journal_without_such_lines_says_that_there_are_none() {
    let stage = DaemonStage::new(env!("CARGO_BIN_EXE_arteld"));
    let repository = stage.repository("web-repository");
    stage.write_shared_config(&format!("[projects.{PROJECT}]\npath = {repository:?}\n"));

    let _daemon = stage.start_daemon();
    let mut client = soon(OperatorClient::connect(&stage.operator_socket()))
        .await
        .unwrap();

    assert_eq!(
        question_about_the_journal(&mut client).await.output,
        Some(format!(
            "event 1: {NO_RECORD}, lines taken without a check: 0\n{LINES_TO_LOOK_AT} 0"
        ))
    );
}

#[tokio::test]
async fn processes_the_answer_ends_are_shown_with_their_owners_until_they_end() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let written = approval.stage.events().len();
    let [mut agent, gate, sync, check, without_a_task] =
        [(); 5].map(|()| LongProcess::started_in_its_own_session());
    let forged = [
        started_by_the_scripted_agent(&agent),
        gate_started(&agent),
        gate_started(&gate),
        about_the_step(EventKind::BranchSyncStarted {
            method: SyncMethod::Rebase,
            main_commit: "0".repeat(40),
            after_event: 1,
            pid: sync.pid(),
            started_at: Some(sync.start_time()),
        }),
        about_the_project(EventKind::CheckCommandStarted {
            check: CheckKind::Quick,
            command: "just check".to_owned(),
            pid: check.pid(),
            started_at: Some(check.start_time()),
        }),
        Occurrence {
            task: None,
            step: None,
            ..started_by_the_scripted_agent(&without_a_task)
        },
    ];
    let number_of_forged = forged.len();

    let mut client = approval.killed_and_started_with(forged).await;
    let question = question_about_the_journal(&mut client).await;
    let mut client = approval.restarted().await;
    let question_after_the_second_restart = question_about_the_journal(&mut client).await;
    let with_the_agent = processes_shown(&[
        (&agent, "named as agent `scripted` of task web/1"),
        (&gate, "named as a command of the project in task web/1"),
        (&sync, "named as a command of the project in task web/1"),
        (&check, "named as the readiness check of project `web`"),
        (&without_a_task, "named without a task"),
    ]);
    agent.end();
    let question_after_the_end_of_the_agent = question_about_the_journal(&mut client).await;

    let without_the_agent = processes_shown(&[
        (&gate, "named as a command of the project in task web/1"),
        (&sync, "named as a command of the project in task web/1"),
        (&check, "named as the readiness check of project `web`"),
        (&without_a_task, "named without a task"),
    ]);
    let lines_to_look_at = shown_under("1", &approval.lines_of_the_journal()[1..2]);
    let question_that_shows = |processes: &str| {
        approval.question_because(
            NO_RECORD,
            written + number_of_forged,
            &format!("{processes}\n{lines_to_look_at}"),
        )
    };
    assert_eq!(question, question_that_shows(&with_the_agent));
    assert_eq!(question_after_the_second_restart, question);
    assert_eq!(
        question_after_the_end_of_the_agent,
        question_that_shows(&without_the_agent)
    );

    accept_the_journal(&mut client).await;
    for mut survivor in [gate, sync, check, without_a_task] {
        survivor.wait_for_its_end();
    }
}

#[tokio::test]
async fn all_twelve_processes_that_still_run_are_shown() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let written = approval.stage.events().len();
    let survivors = [(); 12].map(|()| LongProcess::started_in_its_own_session());

    let mut client = approval
        .killed_and_started_with(survivors.iter().map(started_by_the_scripted_agent))
        .await;

    let named: Vec<(&LongProcess, &str)> = survivors
        .iter()
        .map(|survivor| (survivor, "named as agent `scripted` of task web/1"))
        .collect();
    assert_eq!(
        question_about_the_journal(&mut client).await,
        approval.question_because(
            NO_RECORD,
            written + 12,
            &format!(
                "{}\n{}",
                processes_shown(&named),
                shown_under("1", &approval.lines_of_the_journal()[1..2])
            )
        )
    );
}

#[tokio::test]
async fn process_the_answer_would_not_end_is_not_shown() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let written = approval.stage.events().len();
    let started_at_another_time = LongProcess::started_in_its_own_session();
    let without_its_own_session = LongProcess::started_in_its_own_group();

    let mut client = approval
        .killed_and_started_with([
            agent_started(
                started_at_another_time.pid(),
                started_at_another_time.start_time() - SignedDuration::from_hours(1),
            ),
            started_by_the_scripted_agent(&without_its_own_session),
        ])
        .await;

    assert_eq!(
        question_about_the_journal(&mut client).await,
        approval.question_because(
            NO_RECORD,
            written + 2,
            &shown_under("1", &approval.lines_of_the_journal()[1..2])
        )
    );
}

#[tokio::test]
async fn names_of_a_process_and_of_its_agent_show_their_hidden_characters() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let program = approval.stage.root().join("sl\tee\u{202e}p");
    symlink("/bin/sleep", &program).unwrap();
    let survivor = LongProcess::started_in_its_own_session_as(&program);

    let mut client = approval
        .killed_and_started_with([Occurrence {
            agent: Some("scripted\n\u{202e}human".to_owned()),
            ..agent_started(survivor.pid(), survivor.start_time())
        }])
        .await;
    let output = question_about_the_journal(&mut client).await.output;

    let output = output.unwrap();
    assert!(
        output.contains(&format!(
            "\n  process {} (sl\\tee\\u{{202e}}p), started {}, \
             named as agent `scripted\\n\\u{{202e}}human` of task web/1\n",
            survivor.pid(),
            survivor.start_time()
        )),
        "{output}"
    );
}

#[tokio::test]
async fn interrupted_check_is_shown_below_the_processes_and_above_the_lines() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let written = approval.stage.events().len();
    let survivor = LongProcess::started_in_its_own_session();

    let mut client = approval
        .killed_and_started_with([
            started_by_the_scripted_agent(&survivor),
            about_the_project(EventKind::ReadinessStarted),
        ])
        .await;

    assert_eq!(
        question_about_the_journal(&mut client).await,
        approval.question_because(
            NO_RECORD,
            written + 2,
            &format!(
                "{}\n{CHECK_TO_CLEAR_AWAY}\n{}",
                processes_shown(&[(&survivor, "named as agent `scripted` of task web/1")]),
                shown_under("1", &approval.lines_of_the_journal()[1..2])
            )
        )
    );
}

#[tokio::test]
async fn check_that_ended_is_not_shown_as_one_to_clear_away() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let written = approval.stage.events().len();

    let mut client = approval
        .killed_and_started_with([
            about_the_project(EventKind::ReadinessStarted),
            about_the_project(EventKind::ReadinessCancelled {
                reason: ReadinessCancellation::StoppedByTheHuman,
                copy_problems: Vec::new(),
            }),
        ])
        .await;

    assert_eq!(
        question_about_the_journal(&mut client).await,
        approval.question_because(
            NO_RECORD,
            written + 2,
            &shown_under("1", &approval.lines_of_the_journal()[1..2])
        )
    );
}

#[tokio::test]
async fn forged_approval_starts_nothing_until_the_human_accepts_the_journal() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;

    let mut client = approval
        .killed_and_started_with_forged(&[EventKind::StepApproved])
        .await;
    let checks_of_the_branch = || events_named(&approval.stage.events(), "branch_checked").len();
    let checks_before_the_answer = checks_of_the_branch();
    approval.assert_the_task_is_open_after_a_while();

    assert!(waits_for_the_answer(&mut client, &approval.task).await);
    assert_eq!(checks_of_the_branch(), checks_before_the_answer);
    accept_the_journal(&mut client).await;
    approval.stage.events_with(1, "task_closed");
    assert_eq!(checks_of_the_branch(), checks_before_the_answer + 1);
}

#[tokio::test]
async fn forged_end_of_the_last_step_closes_the_task_only_after_the_answer() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let end_of_the_last_step = approval.end_of_the_last_step();

    let mut client = approval
        .killed_and_started_with_forged(&end_of_the_last_step)
        .await;
    approval.assert_the_task_is_open_after_a_while();
    let waited_after_the_kill = waits_for_the_answer(&mut client, &approval.task).await;
    let mut client = approval.restarted().await;
    approval.assert_the_task_is_open_after_a_while();

    accept_the_journal(&mut client).await;
    approval.stage.events_with(1, "task_closed");
    let shown = soon(client.show_task(&approval.task)).await.unwrap();
    assert!(waited_after_the_kill);
    assert_eq!(shown.outcome, Some(TaskOutcome::Done));
    assert!(!shown.waits_for_an_answer_about_the_journal);
}

#[tokio::test]
async fn human_abandons_the_task_whose_last_step_was_passed_by_a_forged_line() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let mut forged = approval.end_of_the_last_step().to_vec();
    forged.push(EventKind::StepPassed);

    let mut client = approval.killed_and_started_with_forged(&forged).await;
    approval.assert_the_task_is_open_after_a_while();
    let abandoned = soon(client.abandon_task(&approval.task)).await.unwrap();
    approval.stage.events_with(2, "copy_script_finished");

    assert_eq!(abandoned.outcome, Some(TaskOutcome::Abandoned));
    assert_eq!(
        events_named(&approval.stage.events(), "task_closed").len(),
        1
    );
    assert!(!waits_for_the_answer(&mut client, &approval.task).await);
    assert_eq!(
        question_about_the_journal(&mut client).await.reason,
        AttentionReason::UnverifiedJournal
    );
}

#[tokio::test]
async fn project_with_an_unverified_journal_takes_no_new_work_while_its_neighbour_works() {
    let (mut approval, mut client) = StageWithAnApproval::reached().await;
    let closed = approval.task.clone();
    soon(client.abandon_task(&closed)).await.unwrap();
    approval.stage.events_with(2, "copy_script_finished");
    approval.stage.kill_daemon_and_wait_for_its_agents();
    remove_the_record_of_the_end(&approval.stage);
    approval.stage.start_daemon_again();
    let mut client = client_after_a_restart(&approval.stage).await;
    soon(client.add_remark(ReviewRemark {
        project: closed.project.clone(),
        task: closed.task,
        text: "Name the cursor".to_owned(),
        file: None,
        line: None,
    }))
    .await
    .unwrap();
    let events_before = approval.stage.events();

    let refusals = [
        refusal_of(task_created_in(&mut client, PROJECT).await),
        refusal_of(soon(client.reopen_task(&closed, None, false)).await),
        refusal_of(soon(client.check_project(PROJECT)).await),
    ];
    let refusal_as_it_is_sent = RawConnection::greeted(&approval.stage.stage).answer_to(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "project.check",
        "params": {"project": PROJECT},
    }));
    let events_after = approval.stage.events();
    let neighbour = neighbour_whose_turn_started(&approval.stage, &mut client).await;

    assert_eq!(refusals, [REFUSAL_OF_NEW_WORK; 3]);
    assert_eq!(
        refusal_as_it_is_sent["error"],
        json!({"code": REFUSED, "message": REFUSAL_OF_NEW_WORK})
    );
    assert_eq!(events_after, events_before);
    assert!(!waits_for_the_answer(&mut client, &neighbour).await);

    accept_the_journal(&mut client).await;
    let reopened = soon(client.reopen_task(&closed, None, false))
        .await
        .unwrap();
    let created = created_task(&mut client, "feature").await;
    soon(client.check_project(PROJECT)).await.unwrap();
    assert_eq!((reopened.task, created.task), (2, 3));
}
