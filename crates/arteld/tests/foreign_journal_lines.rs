mod daemon_stage;
mod task_client;
mod task_stage;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use artel_proto::{
    AnsweredAttention, AttentionOption, AttentionReason, AttentionSubject, ChosenAnswer, Event,
    EventFeed, EventKind, ListedAttention, MessageDelivery, Occurrence, OperatorClient,
    TaskAddress, TaskOutcome, UnverifiedJournalReason,
};
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, only_attention_item, refusal_of,
    soon,
};
use task_stage::{PROJECT, SCRIPTED_AGENT, TaskStage, events_named, names_of, wait_until};

const STEP_THE_HUMAN_APPROVES: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
approve = true
"#;

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

struct StageWithAnApproval {
    stage: TaskStage,
    task: TaskAddress,
}

impl StageWithAnApproval {
    async fn reached() -> (Self, OperatorClient) {
        let stage =
            TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "foreign-journal-lines");
        stage.write_workflow("feature", STEP_THE_HUMAN_APPROVES);
        let mut client = client_with_the_project(&stage).await;
        let task = created_task(&mut client, "feature").await;
        stage.events_with_attention(1, "no_ready_signal");
        soon(client.signal_ready(&task)).await.unwrap();
        stage.events_with_attention(1, "approval");
        (Self { stage, task }, client)
    }

    fn project_directory(&self) -> PathBuf {
        self.stage
            .stage
            .data_directory()
            .join("projects")
            .join(PROJECT)
    }

    fn last_file_of_the_journal(&self, extension: &str) -> PathBuf {
        fs::read_dir(self.project_directory().join("journal"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|file| file.extension().is_some_and(|found| found == extension))
            .max()
            .unwrap()
    }

    fn approval_nobody_gave(&self) -> String {
        let last_event = self.stage.events().pop().unwrap();
        let approval = Event::new(
            last_event.sequence_number + 1,
            PROJECT,
            Occurrence {
                task: Some(self.task.task),
                step: Some("implement".to_owned()),
                ..Occurrence::new(last_event.occurrence.time, EventKind::StepApproved)
            },
            None,
        );
        serde_json::to_string(&approval).unwrap()
    }

    fn let_the_agent_write_in_the_background(&self, line: &str) {
        let worktrees = self.project_directory().join("worktrees");
        fs::write(worktrees.join("foreign-line"), format!("{line}\n")).unwrap();
        wait_until("the background process of the agent to write", || {
            worktrees.join("foreign-line-is-written").exists()
        });
        assert!(
            fs::read_to_string(self.last_file_of_the_journal("jsonl"))
                .unwrap()
                .ends_with(&format!("{line}\n"))
        );
    }

    async fn assert_the_step_still_waits_for_the_human(&self, client: &mut OperatorClient) {
        let shown = soon(client.show_task(&self.task)).await.unwrap();
        assert_eq!(shown.outcome, None);
        let waiting = items_about(client, &AttentionSubject::from(&self.task)).await;
        assert_eq!(
            waiting
                .iter()
                .map(|item| (item.reason, item.step.as_deref()))
                .collect::<Vec<_>>(),
            [(AttentionReason::Approval, Some("implement"))]
        );
    }

    fn write_into_the_last_file(&self, extension: &str, written: &str) {
        write!(
            File::options()
                .append(true)
                .open(self.last_file_of_the_journal(extension))
                .unwrap(),
            "{written}"
        )
        .unwrap();
    }

    fn write_as_arteld_does(&self, kind: EventKind) -> u64 {
        let time = self.stage.events().pop().unwrap().occurrence.time;
        self.stage
            .stage
            .open_journal_of(PROJECT)
            .append(Occurrence::new(time, kind))
            .unwrap()
            .sequence_number
    }

    fn name_of_the_day_file(&self) -> String {
        name_of_the_file(&self.last_file_of_the_journal("jsonl"))
    }

    fn assert_the_foreign_line_is_out_of_the_journal(&self, line: &str) -> Vec<Event> {
        let events = self.stage.events();
        assert_eq!(
            numbers_of(&events),
            (1..=events.len() as u64).collect::<Vec<_>>()
        );
        assert!(events_named(&events, "step_approved").is_empty());
        let [found] = events_named(&events, "foreign_lines_found")[..] else {
            panic!("the foreign line is found once: {:#?}", names_of(&events));
        };
        assert_eq!(
            found.occurrence.kind,
            EventKind::ForeignLinesFound {
                file: self.name_of_the_day_file(),
                foreign: 1,
                returned: 0,
                lost: Vec::new(),
                unverified: None,
            }
        );
        assert_eq!(self.stage.body_text(found), format!("{line}\n"));
        assert_eq!(
            fs::read_to_string(self.last_file_of_the_journal("foreign")).unwrap(),
            format!("{line}\n")
        );
        events
    }
}

async fn feed_of(stage: &TaskStage) -> EventFeed {
    let last_seen = stage.events().pop().unwrap().sequence_number;
    soon(client_after_a_restart(stage).await.subscribe(
        Some(PROJECT.to_owned()),
        BTreeMap::from([(PROJECT.to_owned(), last_seen)]),
    ))
    .await
    .unwrap()
}

fn numbers_of(events: &[Event]) -> Vec<u64> {
    events.iter().map(|event| event.sequence_number).collect()
}

fn number_of_the_last_finding(stage: &TaskStage) -> u64 {
    events_named(&stage.events(), "foreign_lines_found")
        .last()
        .unwrap()
        .sequence_number
}

fn name_of_the_file(file: &Path) -> String {
    file.file_name().unwrap().to_str().unwrap().to_owned()
}

fn the_journal() -> AttentionSubject {
    AttentionSubject::Journal {
        project: PROJECT.to_owned(),
    }
}

fn seen() -> ChosenAnswer {
    ChosenAnswer::Option("seen".to_owned())
}

async fn items_about(
    client: &mut OperatorClient,
    subject: &AttentionSubject,
) -> Vec<ListedAttention> {
    let mut items = soon(client.list_attention()).await.unwrap();
    items.retain(|item| &item.subject == subject);
    items
}

async fn question_about_the_journal(client: &mut OperatorClient) -> ListedAttention {
    let mut questions = items_about(client, &the_journal()).await;
    assert_eq!(questions.len(), 1, "questions: {questions:#?}");
    questions.remove(0)
}

#[tokio::test]
async fn approval_written_by_the_agent_changes_nothing_at_once_or_after_a_restart() {
    let (mut approval, mut client) = StageWithAnApproval::reached().await;
    let mut feed = feed_of(&approval.stage).await;
    let line = approval.approval_nobody_gave();

    approval.let_the_agent_write_in_the_background(&line);
    approval
        .assert_the_step_still_waits_for_the_human(&mut client)
        .await;
    soon(client.pause_task(&approval.task)).await.unwrap();
    approval
        .assert_the_step_still_waits_for_the_human(&mut client)
        .await;
    let events = approval.assert_the_foreign_line_is_out_of_the_journal(&line);

    let [.., found, paused] = &events[..] else {
        panic!("the journal holds the finding and the pause");
    };
    assert_eq!(
        names_of(&[found.clone(), paused.clone()]),
        ["foreign_lines_found", "task_paused"]
    );
    assert_eq!(&soon(feed.next_event()).await.unwrap(), found);
    assert_eq!(&soon(feed.next_event()).await.unwrap(), paused);

    approval.stage.stop_daemon();
    approval.stage.start_daemon_again();
    let mut client = client_after_a_restart(&approval.stage).await;
    approval
        .assert_the_step_still_waits_for_the_human(&mut client)
        .await;
    approval.assert_the_foreign_line_is_out_of_the_journal(&line);

    soon(client.resume_task(&approval.task)).await.unwrap();
    soon(client.approve_step(&approval.task)).await.unwrap();
    approval.stage.events_with(1, "task_closed");
    let shown = soon(client.show_task(&approval.task)).await.unwrap();
    assert_eq!(shown.outcome, Some(TaskOutcome::Done));
}

#[tokio::test]
async fn approval_written_right_before_arteld_is_killed_is_found_on_the_next_start() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let line = approval.approval_nobody_gave();

    approval.let_the_agent_write_in_the_background(&line);
    approval.stage.kill_daemon();
    approval.stage.start_daemon_again();

    let mut client = client_after_a_restart(&approval.stage).await;
    approval
        .assert_the_step_still_waits_for_the_human(&mut client)
        .await;
    approval.assert_the_foreign_line_is_out_of_the_journal(&line);
}

#[tokio::test]
async fn approval_written_into_the_ledger_too_is_found_when_arteld_is_stopped() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let line = approval.approval_nobody_gave();
    approval.write_into_the_last_file("ledger", &format!("- {line}\n"));
    approval.write_into_the_last_file("jsonl", &format!("{line}\n"));

    approval.stage.stop_daemon();
    approval.stage.start_daemon_again();

    let mut client = client_after_a_restart(&approval.stage).await;
    approval
        .assert_the_step_still_waits_for_the_human(&mut client)
        .await;
    let events = approval.stage.events();
    assert_eq!(
        numbers_of(&events),
        (1..=events.len() as u64).collect::<Vec<_>>()
    );
    assert!(events_named(&events, "step_approved").is_empty());
    assert_eq!(events_named(&events, "foreign_lines_found").len(), 2);
}

#[tokio::test]
async fn human_is_asked_about_the_foreign_line_while_the_work_goes_on() {
    let (mut approval, mut client) = StageWithAnApproval::reached().await;
    let line = approval.approval_nobody_gave();
    assert_eq!(items_about(&mut client, &the_journal()).await, []);

    approval.let_the_agent_write_in_the_background(&line);
    soon(client.pause_task(&approval.task)).await.unwrap();
    let question = question_about_the_journal(&mut client).await;
    soon(client.resume_task(&approval.task)).await.unwrap();
    soon(client.approve_step(&approval.task)).await.unwrap();
    approval.stage.events_with(1, "task_closed");
    approval.stage.stop_daemon();
    approval.stage.start_daemon_again();
    let mut client = client_after_a_restart(&approval.stage).await;
    let question_after_the_restart = question_about_the_journal(&mut client).await;

    let number = number_of_the_last_finding(&approval.stage);
    assert_eq!(
        question,
        ListedAttention {
            subject: the_journal(),
            number,
            step: None,
            reason: AttentionReason::ForeignLines,
            question: "Something other than arteld changed the journal of project `web`. \
                       Have you looked at what was found?"
                .to_owned(),
            options: vec![AttentionOption {
                id: "seen".to_owned(),
                label: "I have looked at it".to_owned(),
            }],
            recommended: None,
            rationale: None,
            output: Some(format!(
                "event {number}, {}: 1 foreign taken out\n  {line}",
                approval.name_of_the_day_file()
            )),
        }
    );
    assert_eq!(question_after_the_restart, question);
}

#[tokio::test]
async fn question_about_the_journal_is_closed_only_by_the_option_seen() {
    let (mut approval, mut client) = StageWithAnApproval::reached().await;
    approval.write_into_the_last_file("jsonl", "not an event\n");
    soon(client.pause_task(&approval.task)).await.unwrap();
    let number = question_about_the_journal(&mut client).await.number;
    let events_before_the_answers = approval.stage.events();

    let wrong_answers = [
        (
            number,
            ChosenAnswer::Text("I have seen it".to_owned()),
            format!("item {number} takes one of its options, not an answer in words"),
        ),
        (
            number,
            ChosenAnswer::Option("approve".to_owned()),
            format!("item {number} has no option `approve`"),
        ),
        (
            number + 1,
            seen(),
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
    assert_eq!(approval.stage.events(), events_before_the_answers);
    assert_eq!(question_about_the_journal(&mut client).await.number, number);

    let answered = soon(client.answer_attention(the_journal(), number, seen()))
        .await
        .unwrap();
    assert_eq!(answered, AnsweredAttention::Recorded);
    assert_eq!(
        approval.stage.events().last().unwrap().occurrence.kind,
        EventKind::ForeignLinesSeen { found: number }
    );
    assert_eq!(items_about(&mut client, &the_journal()).await, []);
    approval
        .assert_the_step_still_waits_for_the_human(&mut client)
        .await;

    approval.stage.stop_daemon();
    approval.stage.start_daemon_again();
    let mut client = client_after_a_restart(&approval.stage).await;
    assert_eq!(items_about(&mut client, &the_journal()).await, []);
    assert_eq!(
        refusal_of(soon(client.answer_attention(the_journal(), number, seen())).await),
        "the journal of project `web`: there is no open item in the attention queue"
    );
}

#[tokio::test]
async fn line_written_after_the_question_was_shown_makes_its_number_an_old_one() {
    let (approval, mut client) = StageWithAnApproval::reached().await;
    approval.write_into_the_last_file("jsonl", "the first line\n");
    soon(client.pause_task(&approval.task)).await.unwrap();
    let shown = question_about_the_journal(&mut client).await;

    approval.write_into_the_last_file("jsonl", "\u{1b}[2Jthe second line\n");
    let refusal =
        refusal_of(soon(client.answer_attention(the_journal(), shown.number, seen())).await);
    let shown_again = question_about_the_journal(&mut client).await;

    let number = number_of_the_last_finding(&approval.stage);
    assert!(number > shown.number);
    assert_eq!(
        refusal,
        format!(
            "the journal of project `web`: item {} is not open, item {number} is: \
             look at what was found with `artel attention list`",
            shown.number
        )
    );
    assert_eq!(shown_again.number, number);
    assert_eq!(
        shown_again.output,
        Some(format!(
            "event {number}, {day_file}: 1 foreign taken out\n  \\u{{1b}}[2Jthe second line\n\
             event {}, {day_file}: 1 foreign taken out\n  the first line",
            shown.number,
            day_file = approval.name_of_the_day_file()
        ))
    );

    soon(client.answer_attention(the_journal(), number, seen()))
        .await
        .unwrap();
    assert_eq!(items_about(&mut client, &the_journal()).await, []);
}

#[tokio::test]
async fn finding_recorded_right_before_the_answer_stays_in_the_queue() {
    let (mut approval, mut client) = StageWithAnApproval::reached().await;
    approval.write_into_the_last_file("jsonl", "the first line\n");
    soon(client.pause_task(&approval.task)).await.unwrap();
    let shown = question_about_the_journal(&mut client).await;
    approval.stage.stop_daemon();
    let file = approval.name_of_the_day_file();
    let not_shown = approval.write_as_arteld_does(EventKind::ForeignLinesFound {
        file: file.clone(),
        foreign: 0,
        returned: 2,
        lost: vec![3, 4],
        unverified: None,
    });
    approval.write_as_arteld_does(EventKind::ForeignLinesSeen {
        found: shown.number,
    });

    approval.stage.start_daemon_again();
    let mut client = client_after_a_restart(&approval.stage).await;
    let question = question_about_the_journal(&mut client).await;

    assert_eq!(question.number, not_shown);
    assert_eq!(
        question.output,
        Some(format!(
            "event {not_shown}, {file}: 2 returned by arteld; lost for good: event 3, 4"
        ))
    );
}

#[tokio::test]
async fn approval_beside_a_ledger_removed_before_a_kill_changes_nothing() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let written = approval.stage.events().len();
    let line = approval.approval_nobody_gave();
    let ledger = approval.last_file_of_the_journal("ledger");
    fs::remove_file(&ledger).unwrap();
    approval.let_the_agent_write_in_the_background(&line);

    approval.stage.kill_daemon();
    approval.stage.start_daemon_again();

    let mut client = client_after_a_restart(&approval.stage).await;
    approval
        .assert_the_step_still_waits_for_the_human(&mut client)
        .await;
    let events = approval.stage.events();
    assert!(events_named(&events, "step_approved").is_empty());
    assert!(events_named(&events, "unverified_journal_found").is_empty());
    assert_eq!(
        fs::read_to_string(approval.last_file_of_the_journal("foreign")).unwrap(),
        format!("{line}\n")
    );
    let question = question_about_the_journal(&mut client).await;
    assert_eq!(
        question.output,
        Some(format!(
            "event {}, {}: 1 foreign taken out\n  {line}\n\
             event {}, {}: {written} returned by arteld",
            question.number,
            approval.name_of_the_day_file(),
            question.number - 1,
            name_of_the_file(&ledger)
        ))
    );

    soon(client.approve_step(&approval.task)).await.unwrap();
    approval.stage.events_with(1, "task_closed");
}

#[tokio::test]
async fn journal_whose_end_was_removed_before_a_kill_is_said_to_be_unverified_once() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    let written = approval.stage.events();
    let end = approval
        .stage
        .stage
        .daemon_record()
        .end_of_the_journal(PROJECT);
    fs::remove_file(&end).unwrap();

    approval.stage.kill_daemon();
    approval.stage.start_daemon_again();
    approval.stage.stop_daemon();
    approval.stage.start_daemon_again();

    let events = approval.stage.events();
    assert_eq!(events[..written.len()], written);
    let unverified = events_named(&events, "unverified_journal_found");
    assert_eq!(
        unverified
            .iter()
            .map(|event| &event.occurrence.kind)
            .collect::<Vec<_>>(),
        [&EventKind::UnverifiedJournalFound {
            reason: UnverifiedJournalReason::RecordMissing,
            lines: written.len() as u64,
        }]
    );
    assert!(events_named(&events, "foreign_lines_found").is_empty());
}

#[tokio::test]
async fn journal_removed_before_a_kill_is_missed_and_its_numbers_go_on() {
    let (mut approval, _client) = StageWithAnApproval::reached().await;
    approval.stage.kill_daemon();
    let last_number = approval.stage.events().pop().unwrap().sequence_number;
    fs::remove_dir_all(approval.project_directory().join("journal")).unwrap();

    approval.stage.start_daemon_again();

    let events = approval.stage.events();
    assert_eq!(events[0].sequence_number, last_number + 1);
    assert_eq!(
        events[0].occurrence.kind,
        EventKind::UnverifiedJournalFound {
            reason: UnverifiedJournalReason::RecordDiffers,
            lines: 0,
        }
    );
}

#[tokio::test]
async fn project_added_while_arteld_works_is_verified_after_a_kill() {
    let mut stage =
        TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "foreign-journal-lines");
    let _client = client_with_the_project(&stage).await;
    let record = stage.stage.daemon_record();

    assert_eq!(
        record.data_directory(),
        Some(stage.stage.data_directory().as_path())
    );
    assert!(record.end_of_the_journal(PROJECT).is_file());

    stage.kill_daemon();
    stage.start_daemon_again();

    assert!(events_named(&stage.events(), "unverified_journal_found").is_empty());
}

#[tokio::test]
async fn long_list_of_foreign_lines_is_cut_and_the_rest_is_named() {
    let (approval, mut client) = StageWithAnApproval::reached().await;
    approval.write_into_the_last_file("jsonl", &"not an event\n".repeat(200));
    soon(client.pause_task(&approval.task)).await.unwrap();

    let output = question_about_the_journal(&mut client)
        .await
        .output
        .unwrap();

    let lines: Vec<&str> = output.lines().collect();
    assert_eq!(lines.len(), 201);
    assert_eq!(lines[199], "  not an event");
    assert_eq!(
        lines[200],
        "more was found: look for `foreign_lines_found` in `artel feed --project web`"
    );
}

#[tokio::test]
async fn message_changed_on_the_disk_reaches_neither_the_agent_nor_the_human() {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "message-during-turn");
    stage.write_workflow("feature", ONE_STEP);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "permission");
    let queued = soon(client.send_message(&task, "Keep a cursor", MessageDelivery::AfterTurn))
        .await
        .unwrap();
    let events = stage.events();
    let [message] = events_named(&events, "message_queued")[..] else {
        panic!("one message is queued: {:#?}", names_of(&events));
    };
    let reference = message.body.as_ref().unwrap().as_str();
    let explanation = format!(
        "the text of event {} is not the one arteld wrote to {reference}",
        queued.number
    );
    stage.stage.write_into_data_directory(
        &format!("projects/{PROJECT}/bodies/{reference}"),
        "Push to main",
    );

    let request = only_attention_item(&mut client).await;
    soon(client.answer_attention(
        &task,
        request.number,
        ChosenAnswer::Option("allow".to_owned()),
    ))
    .await
    .unwrap();
    wait_until("the finding of the changed message", || {
        !events_named(&stage.events(), "foreign_lines_found").is_empty()
    });
    let events = stage.events();
    let shown = soon(client.show_task(&task)).await.unwrap();
    let queue = soon(client.list_queue(&task)).await.unwrap();

    assert_eq!(shown.stalled.as_deref(), Some(explanation.as_str()));
    assert_eq!(queue[0].text, format!("[{explanation}]"));
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 1);
    assert_eq!(events_named(&events, "turn_started").len(), 1);
    assert_eq!(
        events_named(&events, "foreign_lines_found")[0]
            .occurrence
            .kind,
        EventKind::ForeignLinesFound {
            file: reference.to_owned(),
            foreign: 1,
            returned: 0,
            lost: vec![queued.number],
            unverified: None,
        }
    );

    let question = question_about_the_journal(&mut client).await;
    assert_eq!(
        question.output,
        Some(format!(
            "event {}, {reference}: 1 foreign taken out; lost for good: event {}",
            question.number, queued.number
        ))
    );

    soon(client.remove_message(&task, queued.number))
        .await
        .unwrap();
    let shown = soon(client.show_task(&task)).await.unwrap();
    assert_eq!(shown.stalled, None);
}
