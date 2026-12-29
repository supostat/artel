mod task_in_journal;

use artel_core::attention::{
    AgentQuestion, AttentionMatter, DecisionHandling, DecisionOption, DecisionPoint,
};
use artel_core::settings::DecisionMode;
use artel_core::task::{StartOfWork, TaskCommand};
use artel_proto::{CopyScript, EventKind};
use task_in_journal::TaskInJournal;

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
base_gate = false
max_attempts = 1

[[step]]
id = "review"
instruction = "Покажи результат."
approve = "always"
on_fail = "implement"
max_returns = 0
"#;

fn task_before_its_first_turn(template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_from(template);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task
}

fn task_waiting_for_approval() -> TaskInJournal {
    let mut task = task_before_its_first_turn(PLAN_WITH_APPROVAL);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task
}

fn task_with_a_question_of_the_agent(question: AgentQuestion) -> TaskInJournal {
    let mut task = task_before_its_first_turn(PLAN_WITH_APPROVAL);
    let turn = task.start_the_due_turn();
    task.handle(TaskCommand::AskHuman { turn, question });
    task
}

fn task_at_the_attempt_ceiling() -> TaskInJournal {
    let mut task =
        task_before_its_first_turn(IMPLEMENT_WITH_ONE_ATTEMPT_THEN_REVIEW_WITHOUT_RETURNS);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.fail_the_gate_on("cargo test", 101, "test resume ... FAILED");
    task
}

fn task_at_the_return_ceiling() -> TaskInJournal {
    let mut task =
        task_before_its_first_turn(IMPLEMENT_WITH_ONE_ATTEMPT_THEN_REVIEW_WITHOUT_RETURNS);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.handle(TaskCommand::RejectStep);
    task
}

fn where_to_keep_the_cursor() -> AgentQuestion {
    AgentQuestion {
        question: "Где хранить курсор подписки?".to_owned(),
        options: vec![
            "В заголовке журнала".to_owned(),
            "В теле события".to_owned(),
        ],
        recommended: Some("В теле события".to_owned()),
        rationale: Some("Заголовок читают все клиенты.".to_owned()),
    }
}

fn option(id: &str, label: &str) -> DecisionOption {
    DecisionOption {
        id: id.to_owned(),
        label: label.to_owned(),
    }
}

fn decision_point_of(task: &TaskInJournal) -> DecisionPoint {
    task.only_attention_item()
        .matter
        .decision_point()
        .cloned()
        .unwrap()
}

#[test]
fn step_approval_asks_to_approve_or_reject_the_step() {
    let task = task_waiting_for_approval();

    let attention_item = task.only_attention_item();

    assert_eq!(
        attention_item.matter,
        AttentionMatter::StepApproval {
            decision_point: DecisionPoint {
                question: "Approve step `plan`?".to_owned(),
                options: vec![
                    option("approve", "Approve the step"),
                    option("reject", "Reject it and return to step `plan`"),
                ],
                recommended: None,
                rationale: Some(
                    "The step has no gate: it got here by the ready signal.".to_owned()
                ),
            },
            failed_count: None
        }
    );
}

#[test]
fn approval_of_a_step_with_a_gate_names_the_green_gate() {
    let mut task = TaskInJournal::created_from(&PLAN_WITH_APPROVAL.replace(
        "approve = true",
        "approve = true\ngate = [\"cargo test\"]\nbase_gate = false",
    ));
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);

    let decision_point = decision_point_of(&task);

    assert_eq!(
        decision_point.rationale.as_deref(),
        Some("The gate of the step passed.")
    );
}

#[test]
fn question_of_the_agent_numbers_its_options_and_names_the_recommended_one() {
    let task = task_with_a_question_of_the_agent(where_to_keep_the_cursor());

    let attention_item = task.only_attention_item();

    assert_eq!(
        attention_item.matter,
        AttentionMatter::AgentQuestion(DecisionPoint {
            question: "Где хранить курсор подписки?".to_owned(),
            options: vec![
                option("1", "В заголовке журнала"),
                option("2", "В теле события"),
            ],
            recommended: Some("2".to_owned()),
            rationale: Some("Заголовок читают все клиенты.".to_owned()),
        })
    );
}

#[test]
fn question_without_options_is_a_decision_point_without_them() {
    let task = task_with_a_question_of_the_agent(AgentQuestion {
        question: "Как назвать поле курсора?".to_owned(),
        options: Vec::new(),
        recommended: None,
        rationale: None,
    });

    let decision_point = decision_point_of(&task);

    assert_eq!(
        decision_point,
        DecisionPoint {
            question: "Как назвать поле курсора?".to_owned(),
            options: Vec::new(),
            recommended: None,
            rationale: None,
        }
    );
}

#[test]
fn recommendation_that_is_not_among_the_options_is_not_shown() {
    let task = task_with_a_question_of_the_agent(AgentQuestion {
        recommended: Some("В отдельном файле".to_owned()),
        ..where_to_keep_the_cursor()
    });

    let decision_point = decision_point_of(&task);

    assert_eq!(decision_point.recommended, None);
    assert_eq!(decision_point.options.len(), 2);
}

#[test]
fn attempt_ceiling_asks_for_more_attempts_or_abandoning() {
    let task = task_at_the_attempt_ceiling();
    let output_of_the_command = task
        .events()
        .into_iter()
        .find(|event| matches!(event.occurrence.kind, EventKind::GateCommandFinished { .. }))
        .unwrap()
        .body;
    assert!(output_of_the_command.is_some());

    let attention_item = task.only_attention_item();

    assert_eq!(
        attention_item.matter,
        AttentionMatter::AttemptCeiling {
            decision_point: DecisionPoint {
                question: "The gate of step `implement` failed on attempt 1, the last one \
                           allowed. Give the step more attempts or abandon the task?"
                    .to_owned(),
                options: vec![
                    option("continue", "Allow more attempts: 1"),
                    option("abandon", "Abandon the task"),
                ],
                recommended: None,
                rationale: Some(
                    "The last attempt failed: `cargo test` exited with code 101.".to_owned()
                ),
            },
            output: output_of_the_command,
        }
    );
}

#[test]
fn return_ceiling_asks_for_more_returns_or_abandoning() {
    let task = task_at_the_return_ceiling();

    let attention_item = task.only_attention_item();

    assert_eq!(
        attention_item.matter,
        AttentionMatter::ReturnCeiling(DecisionPoint {
            question: "Step `review` is rejected again, and its returns to step `implement` \
                       are used up. Allow more returns or abandon the task?"
                .to_owned(),
            options: vec![
                option("continue", "Allow more returns: 1"),
                option("abandon", "Abandon the task"),
            ],
            recommended: None,
            rationale: Some("The step allows 0 returns for the whole task.".to_owned()),
        })
    );
}

#[test]
fn every_source_waits_for_the_human_in_the_ask_mode() {
    let tasks_at_a_decision = [
        task_waiting_for_approval(),
        task_with_a_question_of_the_agent(where_to_keep_the_cursor()),
        task_at_the_attempt_ceiling(),
        task_at_the_return_ceiling(),
    ];

    for task in &tasks_at_a_decision {
        let decision_point = decision_point_of(task);

        assert_eq!(
            decision_point.handling(DecisionMode::Ask),
            DecisionHandling::WaitForHuman
        );
    }
}

#[test]
fn task_at_a_decision_does_not_move_by_itself() {
    let mut tasks_standing_at_a_decision = [
        task_waiting_for_approval(),
        task_at_the_attempt_ceiling(),
        task_at_the_return_ceiling(),
    ];

    for task in &mut tasks_standing_at_a_decision {
        let later = task.next_moment();

        assert_eq!(task.effects(), []);
        assert_eq!(task.state().consequences(later, StartOfWork::Allowed), []);
    }
}

#[test]
fn items_that_are_not_decisions_carry_no_decision_point() {
    let mut task = TaskInJournal::created_from(PLAN_WITH_APPROVAL);
    task.handle(TaskCommand::RecordCopyScript {
        script: CopyScript::Setup,
        exit_code: Some(2),
        timed_out: false,
    });

    let attention_item = task.only_attention_item();

    assert_eq!(attention_item.matter.decision_point(), None);
}
