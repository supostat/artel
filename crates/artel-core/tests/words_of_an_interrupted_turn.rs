mod task_in_journal;

use artel_core::attention::{AgentQuestion, AttentionAnswer, DecisionOption};
use artel_core::task::{Effect, Remark, TaskCommand};
use artel_proto::{AttentionReason, MessageDelivery};
use task_in_journal::TaskInJournal;

const IMPLEMENT_WITH_A_GATE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["cargo test"]
base_gate = false
"#;

const IMPLEMENT_WITH_APPROVAL: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
approve = true
"#;

const DIALOG_PLAN: &str = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."
mode = "dialog"
approve = true
"#;

const CONNECTION_LOST: &str = "the agent closed the connection";
const INTERRUPTION: &str = "The previous turn was interrupted before it finished. \
                            Continue the step.\n\nTask: Подписка с курсором\n\n";
const WORDS_OF_THE_INTERRUPTED_TURN: &str =
    "The interrupted turn began with these words of the human. Act on what is not done yet.\n\n";

fn task_on(template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_from(template);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task
}

fn fail_the_due_turn(task: &mut TaskInJournal) {
    let turn = task.start_the_due_turn();
    task.interrupt_turn(turn, CONNECTION_LOST);
}

fn text_of_the_due_turn(task: &mut TaskInJournal) -> String {
    if matches!(task.only_effect(), Effect::OpenSession(_)) {
        task.open_session_for("implement", "claude");
    }
    task.render(&task.due_prompt())
}

fn send(task: &mut TaskInJournal, message: &str) {
    task.queue_message(MessageDelivery::AfterTurn, message);
}

fn send_during_the_first_turn(task: &mut TaskInJournal, message: &str) {
    let turn = task.start_the_due_turn();
    send(task, message);
    task.end_turn(turn);
}

#[test]
fn message_of_an_interrupted_turn_goes_out_again_with_the_next_turn() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    send_during_the_first_turn(&mut task, "Начни с журнала.");

    fail_the_due_turn(&mut task);

    assert_eq!(
        text_of_the_due_turn(&mut task),
        format!("{INTERRUPTION}Реализуй.\n\n{WORDS_OF_THE_INTERRUPTED_TURN}Начни с журнала.")
    );
}

#[test]
fn answer_of_an_interrupted_turn_goes_out_again_with_the_next_turn() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    let turn = task.start_the_due_turn();
    task.handle(TaskCommand::AskHuman {
        turn,
        question: AgentQuestion {
            question: "Где хранить курсор?".to_owned(),
            options: Vec::new(),
            recommended: None,
            rationale: None,
        },
    });
    task.end_turn(turn);
    let asked = task.only_attention_item().number;
    task.handle(TaskCommand::AnswerAttention {
        attention: asked,
        answer: AttentionAnswer::Text("В заголовке.".to_owned()),
    });

    fail_the_due_turn(&mut task);

    assert_eq!(
        text_of_the_due_turn(&mut task),
        format!(
            "{INTERRUPTION}Реализуй.\n\n{WORDS_OF_THE_INTERRUPTED_TURN}\
             The human answered your question \"Где хранить курсор?\": В заголовке."
        )
    );
}

#[test]
fn red_gate_of_an_interrupted_turn_is_told_again() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.fail_the_gate_on("cargo test", 101, "test resume ... FAILED");
    let text_about_the_gate = task.render(&task.due_prompt());

    fail_the_due_turn(&mut task);

    assert_eq!(
        text_of_the_due_turn(&mut task),
        format!("{INTERRUPTION}Реализуй.\n\n{text_about_the_gate}")
    );
}

#[test]
fn remarks_of_an_interrupted_turn_are_told_again_with_one_instruction() {
    let mut task = task_on(IMPLEMENT_WITH_APPROVAL);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.handle(TaskCommand::AddRemark(Remark {
        text: "Нет теста на обрыв.".to_owned(),
        place: None,
    }));
    task.handle(TaskCommand::RejectStep);

    fail_the_due_turn(&mut task);

    assert_eq!(
        text_of_the_due_turn(&mut task),
        format!(
            "{INTERRUPTION}Реализуй.\n\n\
             The human rejected step `implement`.\n\nRemarks:\n1. Нет теста на обрыв."
        )
    );
}

#[test]
fn words_outlive_every_failure_and_the_retry_carries_each_of_them_once() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    send_during_the_first_turn(&mut task, "Начни с журнала.");
    fail_the_due_turn(&mut task);
    send(&mut task, "Курсор один на подписчика.");
    task.open_session_for("implement", "claude");
    fail_the_due_turn(&mut task);
    task.open_session_for("implement", "claude");
    fail_the_due_turn(&mut task);

    let item = task.only_attention_item();
    let effects_before_the_answer = task.effects();
    task.answer(item.number, DecisionOption::RETRY);

    assert_eq!(item.matter.reason(), AttentionReason::TurnsKeepFailing);
    assert_eq!(effects_before_the_answer, []);
    assert_eq!(
        text_of_the_due_turn(&mut task),
        format!(
            "{INTERRUPTION}Реализуй.\n\n{WORDS_OF_THE_INTERRUPTED_TURN}\
             Начни с журнала.\n\nКурсор один на подписчика."
        )
    );
}

#[test]
fn words_of_an_interrupted_dialog_wait_for_the_next_message_of_the_human() {
    let mut task = task_on(DIALOG_PLAN);
    send(&mut task, "Начни с журнала.");
    fail_the_due_turn(&mut task);
    let effects_after_the_interruption = task.effects();

    send(&mut task, "Продолжай.");

    assert_eq!(effects_after_the_interruption, []);
    assert_eq!(
        text_of_the_due_turn(&mut task),
        format!(
            "{INTERRUPTION}Составь план.\n\n{WORDS_OF_THE_INTERRUPTED_TURN}\
             Начни с журнала.\n\nПродолжай."
        )
    );
}

#[test]
fn words_of_a_turn_that_the_restart_interrupted_go_out_again() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    send_during_the_first_turn(&mut task, "Начни с журнала.");
    task.start_the_due_turn();

    task.restart_the_daemon();

    assert_eq!(
        text_of_the_due_turn(&mut task),
        format!("{INTERRUPTION}Реализуй.\n\n{WORDS_OF_THE_INTERRUPTED_TURN}Начни с журнала.")
    );
}

#[test]
fn words_that_an_ended_turn_carried_do_not_go_out_again() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    send_during_the_first_turn(&mut task, "Начни с журнала.");
    fail_the_due_turn(&mut task);
    task.open_session_for("implement", "claude");
    let turn = task.start_the_due_turn();
    task.end_turn(turn);
    send(&mut task, "Продолжай.");

    assert_eq!(text_of_the_due_turn(&mut task), "Продолжай.");
}
