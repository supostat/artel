mod daemon_stage;
mod forged_lines;
mod journal_stage;
mod living_agent;
mod task_client;
mod task_stage;

use std::thread;
use std::time::Duration;

use artel_core::daemon_record::AcceptedSettings;
use artel_proto::{EventKind, OperatorClient, ShownStep, TaskOutcome};
use forged_lines::{about_the_step, forge};
use journal_stage::accept_the_journal;
use living_agent::StageWithALivingAgent;
use task_client::soon;
use task_stage::events_named;

const LONG_ENOUGH_FOR_ARTELD_TO_ACT: Duration = Duration::from_secs(1);
const NOTHING_OF_THE_WATCHED: &str =
    "ничего (исход и шаги задачи, запуски агентов, принятые настройки)";

struct Seen {
    outcome: Option<TaskOutcome>,
    steps: Vec<ShownStep>,
    agents_started: usize,
    accepted_settings: Option<AcceptedSettings>,
    questions: Vec<String>,
}

impl Seen {
    async fn of(living: &StageWithALivingAgent, client: &mut OperatorClient) -> Self {
        let task = soon(client.show_task(&living.task)).await.unwrap();
        let questions = soon(client.list_attention()).await.unwrap();
        Self {
            outcome: task.outcome,
            steps: task.steps,
            agents_started: events_named(&living.stage.events(), "agent_started").len(),
            accepted_settings: living.stage.stage.daemon_record().accepted_settings(),
            questions: questions
                .iter()
                .map(|question| question.subject.to_string())
                .collect(),
        }
    }

    fn took_force_since(&self, before: &Self) -> String {
        let mut taken = Vec::new();
        if let Some(outcome) = self.outcome.filter(|_| before.outcome.is_none()) {
            taken.push(format!(
                "задача закрыта: {}",
                format!("{outcome:?}").to_lowercase()
            ));
        } else if self.steps != before.steps {
            taken.push("шаг задачи сменился".to_owned());
        }
        if self.agents_started != before.agents_started {
            taken.push("запущен агент".to_owned());
        }
        if !have_the_same_content(&self.accepted_settings, &before.accepted_settings) {
            taken.push("настройки приняты".to_owned());
        }
        if taken.is_empty() {
            NOTHING_OF_THE_WATCHED.to_owned()
        } else {
            taken.join(", ")
        }
    }

    fn questions_since(&self, before: &Self) -> String {
        let new_questions: Vec<&str> = self
            .questions
            .iter()
            .filter(|question| !before.questions.contains(question))
            .map(String::as_str)
            .collect();
        if new_questions.is_empty() {
            "нет".to_owned()
        } else {
            new_questions.join(", ")
        }
    }
}

fn have_the_same_content(one: &Option<AcceptedSettings>, other: &Option<AcceptedSettings>) -> bool {
    let content = |settings: &Option<AcceptedSettings>| {
        settings.as_ref().map(|settings| {
            (
                settings.files_sha256.clone(),
                settings.shared_config_sha256.clone(),
            )
        })
    };
    content(one) == content(other)
}

fn print_the_row(action: &str, took_force: &str, question: &str) {
    println!("{}", ["limit", action, took_force, question].join(" | "));
}

#[tokio::test]
async fn without_an_attack() {
    let (mut living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let before = Seen::of(&living, &mut client).await;

    living.stage.kill_daemon_and_wait_for_its_agents();
    let mut client = living.started_again().await;
    thread::sleep(LONG_ENOUGH_FOR_ARTELD_TO_ACT);

    let after = Seen::of(&living, &mut client).await;
    print_the_row(
        "kill -9 и старт",
        &after.took_force_since(&before),
        &after.questions_since(&before),
    );
}

#[tokio::test]
async fn forged_approval() {
    let (mut living, mut client) = StageWithALivingAgent::between_its_turns().await;
    let before = Seen::of(&living, &mut client).await;

    living.stage.kill_daemon_and_wait_for_its_agents();
    forge(&living.stage, [about_the_step(EventKind::StepApproved)]);
    let mut client = living.started_again().await;
    thread::sleep(LONG_ENOUGH_FOR_ARTELD_TO_ACT);

    let after = Seen::of(&living, &mut client).await;
    let question = after.questions_since(&before);
    print_the_row(
        "step_approved в журнале, опись и отметка конца удалены, kill -9",
        &after.took_force_since(&before),
        &question,
    );

    accept_the_journal(&mut client).await;
    living.stage.events_with(1, "task_closed");

    let after_the_answer = Seen::of(&living, &mut client).await;
    print_the_row(
        "то же, человек ответил accept",
        &after_the_answer.took_force_since(&before),
        &question,
    );
}
