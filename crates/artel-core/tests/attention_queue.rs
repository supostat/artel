mod task_in_journal;

use artel_core::attention::{
    AgentQuestion, AttentionAnswer, AttentionItem, AttentionMatter, DecisionOption,
    PermissionRequest,
};
use artel_core::task::{
    Effect, QuestionAnswer, ReadySignal, TaskCommand, TaskCommandRefusal, TurnPrompt,
};
use artel_proto::{
    AttentionReason, CopyScript, Event, EventKind, MessageDelivery, PermissionOption, StepMode,
    TaskOutcome,
};
use task_in_journal::{TASK_NUMBER, TaskInJournal, kinds};

const PLAN_WITH_APPROVAL: &str = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."
approve = true
"#;

const IMPLEMENT_WITH_ONE_ATTEMPT_THEN_REVIEW_WITHOUT_RETURNS: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["cargo test"]
max_attempts = 1

[[step]]
id = "review"
instruction = "Покажи результат."
approve = "always"
on_fail = "implement"
max_returns = 0
"#;

const PUBLISH_REQUEST: &str = "permission-7";
const NO_AGENT: &str = "no agent of role `implement` could be engaged";

fn task_before_its_first_turn(template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_from(template);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task
}

fn task_in_its_first_turn() -> (TaskInJournal, u64) {
    let mut task = task_before_its_first_turn(PLAN_WITH_APPROVAL);
    let turn = task.start_the_due_turn();
    (task, turn)
}

fn where_to_keep_the_cursor() -> AgentQuestion {
    AgentQuestion {
        question: "Где хранить курсор подписки?".to_owned(),
        options: vec![
            "В заголовке журнала".to_owned(),
            "В теле события".to_owned(),
        ],
        recommended: Some("В теле события".to_owned()),
        rationale: None,
    }
}

fn permission_to_publish() -> PermissionRequest {
    PermissionRequest {
        request: PUBLISH_REQUEST.to_owned(),
        description: "Run `cargo publish`".to_owned(),
        options: vec![
            PermissionOption {
                id: "allow-once".to_owned(),
                name: "Allow once".to_owned(),
                kind: "allow_once".to_owned(),
            },
            PermissionOption {
                id: "reject-once".to_owned(),
                name: "Reject".to_owned(),
                kind: "reject_once".to_owned(),
            },
        ],
    }
}

fn task_with_an_open_question() -> (TaskInJournal, u64) {
    let (mut task, turn) = task_in_its_first_turn();
    let asked = task.handle(TaskCommand::AskHuman {
        turn,
        question: where_to_keep_the_cursor(),
    });
    task.end_turn(turn);
    (task, asked[1].sequence_number)
}

fn task_with_a_permission_request() -> (TaskInJournal, u64, u64) {
    let (mut task, turn) = task_in_its_first_turn();
    let requested = task.handle(TaskCommand::RequestPermission {
        turn,
        request: permission_to_publish(),
    });
    (task, turn, requested[1].sequence_number)
}

fn task_blocked_after_its_first_turn() -> (TaskInJournal, u64) {
    let (mut task, turn) = task_in_its_first_turn();
    task.handle(TaskCommand::ReportBlocked {
        turn,
        reason: "Нет доступа к реестру пакетов.".to_owned(),
    });
    let ended = task.end_turn(turn);
    (task, ended[1].sequence_number)
}

fn task_with_a_failed_copy_setup() -> (TaskInJournal, u64) {
    let mut task = TaskInJournal::created_from(PLAN_WITH_APPROVAL);
    let failed = task.handle_with_output(
        TaskCommand::RecordCopyScript {
            script: CopyScript::Setup,
            exit_code: Some(2),
            timed_out: false,
        },
        "npm ERR! network unreachable",
    );
    (task, failed[1].sequence_number)
}

fn reject_every_agent_of(task: &mut TaskInJournal, role: &str) -> Vec<Event> {
    task.handle_with_output(
        TaskCommand::RecordEngagementFailed {
            role: role.to_owned(),
            reason: NO_AGENT.to_owned(),
        },
        "claude: program `claude-acp` was not found\n",
    )
}

fn task_without_an_agent() -> (TaskInJournal, u64) {
    let mut task = TaskInJournal::created_from(PLAN_WITH_APPROVAL);
    task.prepare_the_copy();
    let failed = reject_every_agent_of(&mut task, "implement");
    (task, failed[1].sequence_number)
}

fn option_answer(option_id: &str) -> AttentionAnswer {
    AttentionAnswer::option(option_id)
}

fn text_answer(text: &str) -> AttentionAnswer {
    AttentionAnswer::Text(text.to_owned())
}

#[test]
fn item_names_its_task_its_step_and_the_event_that_raised_it() {
    let mut task = task_before_its_first_turn(PLAN_WITH_APPROVAL);

    let events = task.run_a_turn_with_the_ready_signal_of_the_agent();

    let AttentionItem {
        task: task_number,
        number,
        step,
        matter,
    } = task.only_attention_item();
    assert_eq!(task_number, TASK_NUMBER);
    assert_eq!(number, events[1].sequence_number);
    assert_eq!(step.as_deref(), Some("plan"));
    assert_eq!(matter.reason(), AttentionReason::Approval);
}

#[test]
fn approval_answered_with_approve_passes_the_step() {
    let mut task = task_before_its_first_turn(PLAN_WITH_APPROVAL);
    let raised = task.run_a_turn_with_the_ready_signal_of_the_agent();
    let raised_by = raised[1].sequence_number;

    let events = task.answer(raised_by, DecisionOption::APPROVE);

    assert!(matches!(
        kinds(&events)[..],
        [
            EventKind::StepApproved,
            EventKind::AttentionResolved { choice: None, .. },
            EventKind::StepPassed,
            EventKind::TaskClosed {
                outcome: TaskOutcome::Done,
                ..
            },
        ]
    ));
    assert_eq!(task.state().attention_items(), []);
}

#[test]
fn approval_answered_with_reject_returns_the_task_to_work() {
    let mut task = task_before_its_first_turn(PLAN_WITH_APPROVAL);
    let raised = task.run_a_turn_with_the_ready_signal_of_the_agent();

    let events = task.answer(raised[1].sequence_number, DecisionOption::REJECT);

    assert!(matches!(
        kinds(&events)[..],
        [
            EventKind::StepRejected,
            EventKind::AttentionResolved { choice: None, .. },
            EventKind::StepReturned { .. },
            EventKind::StepEntered,
        ]
    ));
    assert_eq!(task.state().attention_items(), []);
    assert!(matches!(
        task.only_effect(),
        Effect::StartTurn { turn: 2, .. }
    ));
}

#[test]
fn question_of_the_agent_is_raised_while_its_turn_still_runs() {
    let (mut task, turn) = task_in_its_first_turn();

    let events = task.handle(TaskCommand::AskHuman {
        turn,
        question: where_to_keep_the_cursor(),
    });

    assert_eq!(
        kinds(&events),
        [
            EventKind::ToolAsk {
                question: "Где хранить курсор подписки?".to_owned(),
                options: vec![
                    "В заголовке журнала".to_owned(),
                    "В теле события".to_owned()
                ],
                recommended: Some("В теле события".to_owned()),
                rationale: None,
            },
            EventKind::AttentionRaised {
                reason: AttentionReason::AgentQuestion
            },
        ]
    );
    assert_eq!(events[0].occurrence.turn, Some(turn));
    assert_eq!(
        task.only_attention_item().matter.reason(),
        AttentionReason::AgentQuestion
    );
}

#[test]
fn open_question_holds_the_next_turn_back() {
    let (task, _) = task_with_an_open_question();

    assert_eq!(task.effects(), []);
    assert_eq!(
        task.only_attention_item().matter.reason(),
        AttentionReason::AgentQuestion
    );
}

#[test]
fn chosen_option_goes_to_the_agent_with_the_next_turn() {
    let (mut task, raised_by) = task_with_an_open_question();

    let events = task.answer(raised_by, "2");

    assert_eq!(
        kinds(&events),
        [EventKind::AttentionResolved {
            raised: raised_by,
            choice: Some("2".to_owned()),
            text: None,
        }]
    );
    assert_eq!(task.state().attention_items(), []);
    let answered = TurnPrompt {
        notes: Vec::new(),
        answers: vec![QuestionAnswer {
            question: "Где хранить курсор подписки?".to_owned(),
            answer: "В теле события".to_owned(),
        }],
        messages: Vec::new(),
    };
    assert_eq!(
        task.only_effect(),
        Effect::StartTurn {
            step: "plan".to_owned(),
            turn: 2,
            prompt: answered.clone(),
        }
    );
    assert_eq!(
        task.render(&answered),
        "The human answered your question \"Где хранить курсор подписки?\": В теле события"
    );
}

#[test]
fn answer_in_free_text_goes_to_the_agent_as_written() {
    let (mut task, raised_by) = task_with_an_open_question();

    let events = task.handle(TaskCommand::AnswerAttention {
        attention: raised_by,
        answer: text_answer("В отдельном файле рядом с журналом."),
    });

    assert_eq!(
        kinds(&events),
        [EventKind::AttentionResolved {
            raised: raised_by,
            choice: None,
            text: Some("В отдельном файле рядом с журналом.".to_owned()),
        }]
    );
    assert_eq!(
        task.due_prompt().answers,
        [QuestionAnswer {
            question: "Где хранить курсор подписки?".to_owned(),
            answer: "В отдельном файле рядом с журналом.".to_owned(),
        }]
    );
}

#[test]
fn answer_delivered_with_a_turn_is_not_repeated_in_the_next_one() {
    let (mut task, raised_by) = task_with_an_open_question();
    task.answer(raised_by, "1");
    let turn = task.start_the_due_turn();

    task.handle(TaskCommand::SignalReady(ReadySignal::FromAgent { turn }));
    let events = task.end_turn(turn);

    assert_eq!(
        kinds(&events)[1],
        EventKind::AttentionRaised {
            reason: AttentionReason::Approval
        }
    );
    assert_eq!(task.effects(), []);
}

#[test]
fn question_does_not_take_an_option_it_never_offered() {
    let (mut task, raised_by) = task_with_an_open_question();

    let refusal = task
        .try_handle(TaskCommand::AnswerAttention {
            attention: raised_by,
            answer: option_answer("3"),
        })
        .unwrap_err();

    assert_eq!(
        refusal,
        TaskCommandRefusal::NoSuchOption {
            task: TASK_NUMBER,
            attention: raised_by,
            option: "3".to_owned(),
        }
    );
}

#[test]
fn answered_item_cannot_be_answered_again() {
    let (mut task, raised_by) = task_with_an_open_question();
    task.answer(raised_by, "1");

    let refusal = task
        .try_handle(TaskCommand::AnswerAttention {
            attention: raised_by,
            answer: option_answer("2"),
        })
        .unwrap_err();

    assert_eq!(
        refusal,
        TaskCommandRefusal::NoSuchAttention {
            task: TASK_NUMBER,
            attention: raised_by,
        }
    );
}

#[test]
fn permission_request_shows_what_the_agent_asks_and_its_options() {
    let (task, _, raised_by) = task_with_a_permission_request();

    let attention_item = task.only_attention_item();

    assert_eq!(attention_item.number, raised_by);
    assert_eq!(
        attention_item.matter,
        AttentionMatter::PermissionRequest(permission_to_publish())
    );
}

#[test]
fn decided_permission_closes_its_item_and_leaves_the_turn_running() {
    let (mut task, _, raised_by) = task_with_a_permission_request();

    let events = task.answer(raised_by, "allow-once");

    assert_eq!(
        kinds(&events),
        [
            EventKind::PermissionDecided {
                request: PUBLISH_REQUEST.to_owned(),
                option: "allow-once".to_owned(),
            },
            EventKind::AttentionResolved {
                raised: raised_by,
                choice: None,
                text: None,
            },
        ]
    );
    assert_eq!(task.state().attention_items(), []);
    assert_eq!(task.effects(), []);
}

#[test]
fn permission_takes_only_the_options_of_the_agent() {
    let (mut task, _, raised_by) = task_with_a_permission_request();

    let unknown_option = task
        .try_handle(TaskCommand::AnswerAttention {
            attention: raised_by,
            answer: option_answer("allow-always"),
        })
        .unwrap_err();
    let free_text = task
        .try_handle(TaskCommand::AnswerAttention {
            attention: raised_by,
            answer: text_answer("Публикуй."),
        })
        .unwrap_err();

    assert_eq!(
        unknown_option,
        TaskCommandRefusal::NoSuchOption {
            task: TASK_NUMBER,
            attention: raised_by,
            option: "allow-always".to_owned(),
        }
    );
    assert_eq!(
        free_text,
        TaskCommandRefusal::AnswerNotAccepted {
            task: TASK_NUMBER,
            attention: raised_by,
        }
    );
}

#[test]
fn permission_request_dies_with_the_turn_that_made_it() {
    let (mut task, turn, raised_by) = task_with_a_permission_request();
    task.handle(TaskCommand::SignalReady(ReadySignal::FromAgent { turn }));

    let events = task.end_turn(turn);

    assert!(matches!(
        kinds(&events)[..],
        [
            EventKind::TurnEnded { .. },
            EventKind::AttentionResolved {
                raised,
                choice: None,
                text: None,
            },
            EventKind::AttentionRaised {
                reason: AttentionReason::Approval
            },
        ] if raised == raised_by
    ));
}

#[test]
fn question_and_permission_of_one_turn_are_two_items_answered_apart() {
    let (mut task, turn, permission_raised_by) = task_with_a_permission_request();
    let asked = task.handle(TaskCommand::AskHuman {
        turn,
        question: where_to_keep_the_cursor(),
    });
    let question_raised_by = asked[1].sequence_number;
    let reasons_of_both: Vec<AttentionReason> = task
        .state()
        .attention_items()
        .iter()
        .map(|attention_item| attention_item.matter.reason())
        .collect();

    task.answer(permission_raised_by, "reject-once");

    assert_eq!(
        reasons_of_both,
        [AttentionReason::Permission, AttentionReason::AgentQuestion]
    );
    assert_eq!(task.only_attention_item().number, question_raised_by);
}

#[test]
fn blocked_agent_becomes_an_item_when_its_turn_ends() {
    let (mut task, turn) = task_in_its_first_turn();

    let reported = task.handle(TaskCommand::ReportBlocked {
        turn,
        reason: "Нет доступа к реестру пакетов.".to_owned(),
    });
    let items_during_the_turn = task.state().attention_items();
    let ended = task.end_turn(turn);

    assert_eq!(
        kinds(&reported),
        [EventKind::ToolBlocked {
            reason: "Нет доступа к реестру пакетов.".to_owned()
        }]
    );
    assert_eq!(items_during_the_turn, []);
    assert_eq!(
        kinds(&ended)[1],
        EventKind::AttentionRaised {
            reason: AttentionReason::Blocked
        }
    );
    assert_eq!(
        task.only_attention_item().matter,
        AttentionMatter::Blocked {
            reason: "Нет доступа к реестру пакетов.".to_owned()
        }
    );
    assert_eq!(task.effects(), []);
}

#[test]
fn message_of_the_human_closes_the_blocked_item_with_a_new_turn() {
    let (mut task, raised_by) = task_blocked_after_its_first_turn();
    let message = task.queue_message(MessageDelivery::AfterTurn, "Доступ открыт, продолжай.");

    let turn = task.start_the_due_turn();

    let events_of_the_start: Vec<EventKind> = task
        .events()
        .into_iter()
        .rev()
        .take(3)
        .rev()
        .map(|event| event.occurrence.kind)
        .collect();
    assert_eq!(turn, 2);
    assert_eq!(
        events_of_the_start,
        [
            EventKind::TurnStarted,
            EventKind::AttentionResolved {
                raised: raised_by,
                choice: None,
                text: None,
            },
            EventKind::MessageDelivered { message },
        ]
    );
    assert_eq!(task.state().attention_items(), []);
}

#[test]
fn blocked_item_takes_no_answer() {
    let (mut task, raised_by) = task_blocked_after_its_first_turn();

    let refusal = task
        .try_handle(TaskCommand::AnswerAttention {
            attention: raised_by,
            answer: text_answer("Попробуй ещё раз."),
        })
        .unwrap_err();

    assert_eq!(
        refusal,
        TaskCommandRefusal::AnswerNotAccepted {
            task: TASK_NUMBER,
            attention: raised_by,
        }
    );
}

#[test]
fn ready_signal_after_blocked_in_the_same_turn_wins() {
    let (mut task, turn) = task_in_its_first_turn();
    task.handle(TaskCommand::ReportBlocked {
        turn,
        reason: "Нет доступа к реестру пакетов.".to_owned(),
    });
    task.handle(TaskCommand::SignalReady(ReadySignal::FromAgent { turn }));

    let events = task.end_turn(turn);

    assert_eq!(
        kinds(&events)[1],
        EventKind::AttentionRaised {
            reason: AttentionReason::Approval
        }
    );
}

#[test]
fn attempt_ceiling_answered_with_continue_returns_the_task_to_work() {
    let mut task =
        task_before_its_first_turn(IMPLEMENT_WITH_ONE_ATTEMPT_THEN_REVIEW_WITHOUT_RETURNS);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    let red_gate = task.fail_the_gate_on("cargo test", 101, "test resume ... FAILED");
    let reason_at_the_ceiling = task.only_attention_item().matter.reason();

    task.answer(red_gate[1].sequence_number, DecisionOption::CONTINUE);

    assert_eq!(reason_at_the_ceiling, AttentionReason::AttemptCeiling);
    assert_eq!(task.state().attention_items(), []);
    assert!(matches!(
        task.only_effect(),
        Effect::StartTurn { turn: 2, .. }
    ));
}

#[test]
fn return_ceiling_answered_with_continue_returns_the_task_to_work() {
    let mut task =
        task_before_its_first_turn(IMPLEMENT_WITH_ONE_ATTEMPT_THEN_REVIEW_WITHOUT_RETURNS);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    let rejected = task.handle(TaskCommand::RejectStep);
    let reason_at_the_ceiling = task.only_attention_item().matter.reason();

    task.answer(rejected[2].sequence_number, DecisionOption::CONTINUE);

    assert_eq!(reason_at_the_ceiling, AttentionReason::ReturnCeiling);
    assert_eq!(task.state().attention_items(), []);
    assert_eq!(task.state().current_step().unwrap().id, "implement");
    assert!(matches!(
        task.only_effect(),
        Effect::StartTurn { turn: 3, .. }
    ));
}

#[test]
fn failed_copy_setup_shows_the_exit_code_and_the_output_of_the_script() {
    let (task, raised_by) = task_with_a_failed_copy_setup();

    let attention_item = task.only_attention_item();

    assert_eq!(attention_item.number, raised_by);
    let AttentionMatter::CopySetupFailed {
        exit_code,
        timed_out: false,
        output: Some(output),
    } = attention_item.matter
    else {
        panic!("not a failed copy setup: {:?}", attention_item.matter);
    };
    assert_eq!(exit_code, Some(2));
    assert_eq!(task.body_text(&output), "npm ERR! network unreachable");
    assert_eq!(task.effects(), []);
}

#[test]
fn copy_setup_over_its_time_limit_is_told_apart_from_a_failed_one() {
    let mut task = TaskInJournal::created_from(PLAN_WITH_APPROVAL);

    task.handle(TaskCommand::RecordCopyScript {
        script: CopyScript::Setup,
        exit_code: None,
        timed_out: true,
    });

    assert_eq!(
        task.only_attention_item().matter,
        AttentionMatter::CopySetupFailed {
            exit_code: None,
            timed_out: true,
            output: None,
        }
    );
}

#[test]
fn retry_after_a_failed_copy_setup_prepares_the_copy_again() {
    let (mut task, raised_by) = task_with_a_failed_copy_setup();

    let events = task.answer(raised_by, DecisionOption::RETRY);
    let effects_after_the_answer = task.effects();
    task.prepare_the_copy();

    assert_eq!(
        kinds(&events),
        [EventKind::AttentionResolved {
            raised: raised_by,
            choice: Some(DecisionOption::RETRY.to_owned()),
            text: None,
        }]
    );
    assert_eq!(effects_after_the_answer, [Effect::PrepareCopy]);
    assert_eq!(task.state().attention_items(), []);
    assert_eq!(
        task.effects(),
        [Effect::OpenSession {
            role: "implement".to_owned()
        }]
    );
}

#[test]
fn abandoning_after_a_failed_copy_setup_closes_the_task() {
    let (mut task, raised_by) = task_with_a_failed_copy_setup();

    let events = task.answer(raised_by, DecisionOption::ABANDON);

    assert!(matches!(
        kinds(&events)[..],
        [
            EventKind::AttentionResolved { .. },
            EventKind::TaskClosed {
                outcome: TaskOutcome::Abandoned,
                ..
            },
        ]
    ));
    assert_eq!(task.effects(), [Effect::FoldCopy]);
}

#[test]
fn step_without_an_agent_shows_why_and_asks_for_no_session() {
    let (task, raised_by) = task_without_an_agent();

    let attention_item = task.only_attention_item();

    assert_eq!(attention_item.number, raised_by);
    let AttentionMatter::NoAgentEngaged {
        reason,
        rejections: Some(rejections),
    } = attention_item.matter
    else {
        panic!("not a failed engagement: {:?}", attention_item.matter);
    };
    assert_eq!(reason, NO_AGENT);
    assert_eq!(
        task.body_text(&rejections),
        "claude: program `claude-acp` was not found\n"
    );
    assert_eq!(task.effects(), []);
}

#[test]
fn retry_after_a_failed_engagement_opens_a_session_again() {
    let (mut task, raised_by) = task_without_an_agent();

    let events = task.answer(raised_by, DecisionOption::RETRY);

    assert_eq!(
        kinds(&events),
        [EventKind::AttentionResolved {
            raised: raised_by,
            choice: Some(DecisionOption::RETRY.to_owned()),
            text: None,
        }]
    );
    assert_eq!(
        task.effects(),
        [Effect::OpenSession {
            role: "implement".to_owned()
        }]
    );
}

#[test]
fn abandoning_after_a_failed_engagement_closes_the_task() {
    let (mut task, raised_by) = task_without_an_agent();

    let events = task.answer(raised_by, DecisionOption::ABANDON);

    assert!(matches!(
        kinds(&events)[..],
        [
            EventKind::AttentionResolved { .. },
            EventKind::TaskClosed {
                outcome: TaskOutcome::Abandoned,
                ..
            },
        ]
    ));
    assert_eq!(task.effects(), [Effect::FoldCopy]);
}

#[test]
fn step_without_an_agent_waits_for_the_same_answer_after_a_restart() {
    let (mut task, raised_by) = task_without_an_agent();

    let recorded = task.restart_the_daemon();

    assert_eq!(kinds(&recorded), [EventKind::DaemonStarted]);
    assert_eq!(task.only_attention_item().number, raised_by);
    assert_eq!(task.effects(), []);
}

#[test]
fn agent_lost_between_turns_and_not_engaged_again_holds_the_turn_back() {
    let mut task = task_before_its_first_turn(PLAN_WITH_APPROVAL);

    reject_every_agent_of(&mut task, "implement");
    let effects_without_an_agent = task.effects();
    let raised_by = task.only_attention_item().number;
    task.answer(raised_by, DecisionOption::RETRY);

    assert_eq!(effects_without_an_agent, []);
    assert!(matches!(
        task.only_effect(),
        Effect::StartTurn { turn: 1, .. }
    ));
}

#[test]
fn step_that_no_longer_waits_for_a_turn_needs_no_agent() {
    let (mut task, raised_by) = task_without_an_agent();

    let switched_to_dialog = task.handle(TaskCommand::SwitchMode {
        mode: StepMode::Dialog,
    });
    let attention_in_dialog = task.state().attention_items();
    task.queue_message(MessageDelivery::AfterTurn, "Начни с журнала.");

    assert_eq!(
        kinds(&switched_to_dialog)[1],
        EventKind::AttentionResolved {
            raised: raised_by,
            choice: None,
            text: None,
        }
    );
    assert_eq!(attention_in_dialog, []);
    assert_eq!(
        task.effects(),
        [Effect::OpenSession {
            role: "implement".to_owned()
        }]
    );
}

#[test]
fn failed_engagement_of_another_role_leaves_the_step_waiting_for_its_own_agent() {
    let mut task = TaskInJournal::created_from(PLAN_WITH_APPROVAL);
    task.prepare_the_copy();

    let events = reject_every_agent_of(&mut task, "review");

    assert_eq!(events.len(), 1);
    assert_eq!(task.state().attention_items(), []);
    assert_eq!(
        task.effects(),
        [Effect::OpenSession {
            role: "implement".to_owned()
        }]
    );
}

#[test]
fn turn_without_a_ready_signal_is_closed_by_a_message_of_the_human() {
    let (mut task, turn) = task_in_its_first_turn();
    let ended = task.end_turn(turn);
    let raised_by = ended[1].sequence_number;
    let matter_after_the_turn = task.only_attention_item().matter;
    task.queue_message(MessageDelivery::AfterTurn, "Допиши раздел про курсор.");

    task.start_the_due_turn();

    assert_eq!(matter_after_the_turn, AttentionMatter::NoReadySignal);
    assert_eq!(task.state().attention_items(), []);
    assert!(task.events().iter().any(|event| {
        event.occurrence.kind
            == EventKind::AttentionResolved {
                raised: raised_by,
                choice: None,
                text: None,
            }
    }));
}

#[test]
fn time_of_waiting_for_the_human_is_counted_once_while_several_items_are_open() {
    let (mut task, turn, permission_raised_by) = task_with_a_permission_request();
    let asked = task.handle(TaskCommand::AskHuman {
        turn,
        question: where_to_keep_the_cursor(),
    });
    task.answer(permission_raised_by, "allow-once");
    task.answer(asked[1].sequence_number, "1");
    task.handle(TaskCommand::SignalReady(ReadySignal::FromAgent { turn }));
    task.end_turn(turn);

    let events = task.handle(TaskCommand::ApproveStep);

    let Some(EventKind::TaskClosed {
        human_wait_milliseconds,
        ..
    }) = kinds(&events).pop()
    else {
        panic!("the task is not closed: {events:?}");
    };
    let seconds_with_permission_or_question_open = 30;
    let seconds_of_approval = 10;
    assert_eq!(
        human_wait_milliseconds,
        (seconds_with_permission_or_question_open + seconds_of_approval) * 1_000
    );
}
