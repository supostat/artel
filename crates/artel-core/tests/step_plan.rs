mod task_in_journal;

use std::fs;
use std::path::Path;

use artel_core::attention::DecisionOption;
use artel_core::settings::SettingsError;
use artel_core::task::{Effect, ReadySignal, TaskCommand, TaskCommandRefusal};
use artel_core::workflow::StepPlan;
use artel_proto::{
    AttentionReason, BranchCommit, BranchLag, CheckedBranch, Event, EventKind, FinishedSync,
    StepLeave, StepProgress, TaskAddress,
};
use task_in_journal::{DemoProject, TASK_NUMBER, TaskInJournal, kinds, owned};

const BRANCH: &str = "task/1-podpiska-s-kursorom";
const MAIN_BRANCH: &str = "refs/heads/main";
const COMMIT_OF_THE_CHECK: &str = "b000000000000000000000000000000000000000";
const COUNTED_TESTS: &str = "[gate]\ncount = \"make count\"\n";
const PROTECTED_TESTS: &str = "[gate]\nprotect = [\"tests/**\"]\n";

const EVERY_FIELD: &str = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план.\r\nЦитата: \"\"\"план\"\"\", путь C:\\work и 'апостроф'.\n\tС отступом.\n"
mode = "dialog"
role = "review"
approve = "always"
quick = []

[[step]]
id = "implement"
instruction = "Реализуй план:\n\n1. код\n2. тесты"
when = ["test -d migrations", "grep -q \"x y\" 'file'"]
gate = ["make test", "grep -q \"x y\" 'file'"]
timeout = "90s"
max_attempts = 5

[[step]]
id = "check \"it\""
instruction = 'Проверь "всё" и \n оставь'
gate = ["make lint"]
quick = ["cargo check"]
timeout = "250ms"
approve = true
on_fail = "implement"
max_returns = 0
"#;

const FOUR_STEPS: &str = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false

[[step]]
id = "polish"
instruction = "Доделай."

[[step]]
id = "docs"
instruction = "Опиши."
"#;

const APPROVED_GATE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false
approve = true
max_attempts = 2
"#;

const APPROVED_GATE_BEFORE_THE_LAST_STEP: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false
approve = true

[[step]]
id = "polish"
instruction = "Доделай."
"#;

const APPROVAL_WITHOUT_A_GATE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
approve = true
max_attempts = 2
"#;

const QUICK_CHECK_BEFORE_THE_GATE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
quick = ["make quick"]
gate = ["make test"]
base_gate = false
"#;

const THREE_ATTEMPTS: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false
max_attempts = 3
"#;

const ADDED_STEP: &str = "\n[[step]]\nid = \"extra\"\ninstruction = \"Ещё шаг.\"\n";

fn printed_plan_of(task: &TaskInJournal) -> String {
    let address = TaskAddress {
        project: "demo".to_owned(),
        task: TASK_NUMBER,
    };
    task.state()
        .step_plan()
        .text(&address, |_| StepProgress::Waiting)
}

fn read_plan(task: &TaskInJournal, text: &str, file: &Path) -> Result<StepPlan, SettingsError> {
    StepPlan::read(text, file, task.state().steps(), task.settings())
}

fn change_steps(
    task: &mut TaskInJournal,
    plan: &str,
) -> Result<Vec<EventKind>, TaskCommandRefusal> {
    let plan = read_plan(task, plan, Path::new("/plans/plan.toml")).unwrap();
    task.try_handle(TaskCommand::ChangeSteps(plan))
        .map(|events| kinds(&events))
}

fn plan_with(task: &TaskInJournal, before: &str, after: &str) -> String {
    let printed = printed_plan_of(task);
    assert_eq!(printed.matches(before).count(), 1, "{before}: {printed}");
    printed.replace(before, after)
}

fn replace_in_the_plan(task: &mut TaskInJournal, before: &str, after: &str) -> Vec<EventKind> {
    let plan = plan_with(task, before, after);
    change_steps(task, &plan).unwrap()
}

fn give_the_next_step_a_condition(task: &mut TaskInJournal) {
    replace_in_the_plan(
        task,
        "id = \"polish\"\n",
        "id = \"polish\"\nwhen = [\"make changed\"]\n",
    );
}

fn add_a_step(task: &mut TaskInJournal) -> Vec<EventKind> {
    let plan = printed_plan_of(task) + ADDED_STEP;
    change_steps(task, &plan).unwrap()
}

fn remove_the_step(task: &mut TaskInJournal, id: &str) -> Vec<EventKind> {
    let plan = plan_without_the_step(&printed_plan_of(task), id);
    change_steps(task, &plan).unwrap()
}

fn plan_without_the_step(plan: &str, id: &str) -> String {
    let (head, steps) = parts_of(plan);
    let rest: Vec<&str> = steps
        .into_iter()
        .filter(|step| !step.starts_with(&format!("id = \"{id}\"\n")))
        .collect();
    joined(head, &rest)
}

fn parts_of(plan: &str) -> (&str, Vec<&str>) {
    let mut parts = plan.split("[[step]]\n");
    (parts.next().unwrap(), parts.collect())
}

fn joined(head: &str, steps: &[&str]) -> String {
    [head]
        .into_iter()
        .chain(steps.iter().copied())
        .collect::<Vec<_>>()
        .join("[[step]]\n")
}

fn task_with_a_session(task: TaskInJournal, role: &str) -> TaskInJournal {
    let mut task = task;
    task.prepare_the_copy_made_from(Some(MAIN_BRANCH), BRANCH);
    task.open_session_for(role, "claude");
    task
}

fn task_before_its_first_turn(template: &str) -> TaskInJournal {
    task_with_a_session(TaskInJournal::created_from(template), "implement")
}

fn task_with_the_config(project_config: &str, template: &str) -> TaskInJournal {
    task_with_a_session(
        TaskInJournal::created_in(DemoProject::with_config_and_feature_template(
            project_config,
            template,
        )),
        "implement",
    )
}

fn task_on_its_second_step() -> TaskInJournal {
    let mut task = task_before_its_first_turn(FOUR_STEPS);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    assert_eq!(current_step_of(&task), "implement");
    task
}

fn task_waiting_for_the_approval_of_its_last_step() -> TaskInJournal {
    let mut task = task_before_its_first_turn(APPROVED_GATE);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(ready_branch());
    task.finish_the_gate(true);
    task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &[]);
    assert!(asks_for_the_approval(&task));
    task
}

fn task_waiting_for_the_approval_before_its_last_step() -> TaskInJournal {
    let mut task = task_before_its_first_turn(APPROVED_GATE_BEFORE_THE_LAST_STEP);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(ready_branch());
    task.finish_the_gate(true);
    assert!(asks_for_the_approval(&task));
    task
}

fn task_at_its_attempt_ceiling() -> TaskInJournal {
    let mut task = task_before_its_first_turn(THREE_ATTEMPTS);
    fail_the_gate_after_a_turn(&mut task);
    fail_the_gate_after_a_turn(&mut task);
    fail_the_gate_after_a_turn(&mut task);
    assert!(stands_at_the_ceiling(&task));
    task
}

fn fail_the_gate_after_a_turn(task: &mut TaskInJournal) {
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(ready_branch());
    task.finish_the_gate(false);
}

fn stands_at_the_ceiling(task: &TaskInJournal) -> bool {
    task.state()
        .attention_items()
        .iter()
        .any(|item| item.matter.reason() == AttentionReason::AttemptCeiling)
}

fn asks_for_the_approval(task: &TaskInJournal) -> bool {
    task.effects().is_empty()
        && task.only_attention_item().matter.reason() == AttentionReason::Approval
}

fn current_step_of(task: &TaskInJournal) -> &str {
    &task.state().current_step().unwrap().id
}

fn step_ids_of(task: &TaskInJournal) -> Vec<&str> {
    task.state()
        .steps()
        .iter()
        .map(|step| step.id.as_str())
        .collect()
}

fn ready_branch() -> CheckedBranch {
    CheckedBranch {
        current_branch: Some(BRANCH.to_owned()),
        commits: vec![BranchCommit {
            commit: "c0ffee".to_owned(),
            author: "Agent".to_owned(),
            subject: "Add the cursor".to_owned(),
            earlier: false,
        }],
        ..CheckedBranch::default()
    }
}

fn branch_behind() -> CheckedBranch {
    CheckedBranch {
        lag: Some(BranchLag {
            main_commit: "abc123".to_owned(),
            commits_behind: 2,
        }),
        ..ready_branch()
    }
}

fn check_of_the_branch() -> Effect {
    Effect::CheckBranch {
        step: "implement".to_owned(),
    }
}

fn gate_of(attempt: u64, commands: &[&str]) -> Effect {
    Effect::RunGate {
        step: "implement".to_owned(),
        attempt,
        commands: owned(commands),
    }
}

fn steps_changed(task: &TaskInJournal) -> EventKind {
    EventKind::StepsChanged {
        steps: task.state().steps().to_vec(),
    }
}

fn number_of_the_last_change(events: &[Event]) -> u64 {
    events
        .iter()
        .rev()
        .find(|event| matches!(event.occurrence.kind, EventKind::StepsChanged { .. }))
        .unwrap()
        .sequence_number
}

#[test]
fn printed_plan_is_taken_back_without_a_change() {
    let mut task = task_with_a_session(
        TaskInJournal::created_in(DemoProject::with_config_and_feature_template(
            "[gate]\nquick = [\"make quick\"]\n",
            EVERY_FIELD,
        )),
        "review",
    );
    let steps = task.state().steps().to_vec();
    let printed = printed_plan_of(&task);

    let read = read_plan(&task, &printed, Path::new("/plans/plan.toml")).unwrap();
    let events = change_steps(&mut task, &printed).unwrap();

    assert_eq!(read.steps, steps, "{printed}");
    assert_eq!(steps[1].quick, ["make quick"]);
    assert_eq!(
        steps[1].when,
        ["test -d migrations", "grep -q \"x y\" 'file'"]
    );
    assert_eq!(events, []);
}

#[test]
fn printed_plan_shows_whole_steps_and_the_state_of_each() {
    let task = task_before_its_first_turn(
        r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй:\n- код\n- тесты"
gate = ["make test"]
base_gate = false
timeout = "90s"

[[step]]
id = "check"
instruction = "Проверь."
when = ["test -d migrations", "make changed"]
approve = true
on_fail = "implement"
max_returns = 1
"#,
    );
    let address = TaskAddress {
        project: "demo".to_owned(),
        task: TASK_NUMBER,
    };

    let printed = task.state().step_plan().text(&address, |step| {
        if step.id == "implement" {
            StepProgress::Current
        } else {
            StepProgress::Waiting
        }
    });

    assert_eq!(
        printed,
        r#"# Steps of task demo/1. Change them here and pass the file back:
#   artel task steps demo/1 --from <file>
# Steps that wait can be changed, added, moved and removed. The current step can
# change its gate, quick, max_attempts and timeout, the steps before it nothing.
revision = 1

# current
[[step]]
id = "implement"
role = "implement"
mode = "auto"
gate = ["make test"]
quick = []
max_attempts = 3
timeout = "90s"
instruction = """
Реализуй:
- код
- тесты"""

# waiting
[[step]]
id = "check"
role = "implement"
mode = "auto"
when = ["test -d migrations", "make changed"]
gate = []
quick = []
approve = true
on_fail = "implement"
max_returns = 1
max_attempts = 3
instruction = "Проверь."
"#
    );
}

#[test]
fn instruction_that_looks_like_a_path_is_taken_back_as_the_text_it_is() {
    let mut task = task_on_its_second_step();
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("docs.md"), "notes.md").unwrap();
    let plan = plan_with(&task, "\"Опиши.\"", "\"docs.md\"");
    let plan = read_plan(&task, &plan, &directory.path().join("plan.toml")).unwrap();
    task.handle(TaskCommand::ChangeSteps(plan));
    let printed = printed_plan_of(&task);

    let events = change_steps(&mut task, &printed).unwrap();

    assert_eq!(task.state().steps()[3].instruction, "notes.md");
    assert_eq!(events, []);
}

#[test]
fn steps_after_the_current_one_are_added_moved_changed_and_removed() {
    let mut task = task_on_its_second_step();
    let printed = printed_plan_of(&task).replace("Опиши.", "Опиши коротко.");
    let (head, steps) = parts_of(&printed);
    let plan = joined(head, &[steps[0], steps[1], steps[3]]) + ADDED_STEP;

    let events = change_steps(&mut task, &plan).unwrap();
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);

    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0], steps_changed(&task));
    assert_eq!(step_ids_of(&task), ["plan", "implement", "docs", "extra"]);
    assert_eq!(current_step_of(&task), "docs");
    let first_words_of_the_step = task.render(&task.due_prompt());
    assert!(
        first_words_of_the_step.contains("Опиши коротко."),
        "{first_words_of_the_step}"
    );
}

#[test]
fn condition_is_added_changed_and_taken_away_at_the_steps_that_wait() {
    let mut task = task_on_its_second_step();
    let condition_of_the_next_step = |task: &TaskInJournal| task.state().steps()[2].when.clone();

    give_the_next_step_a_condition(&mut task);
    let added = condition_of_the_next_step(&task);
    replace_in_the_plan(&mut task, "[\"make changed\"]", "[\"test -d migrations\"]");
    let changed = condition_of_the_next_step(&task);
    replace_in_the_plan(&mut task, "when = [\"test -d migrations\"]\n", "");
    let taken_away = condition_of_the_next_step(&task);

    assert_eq!(added, ["make changed"]);
    assert_eq!(changed, ["test -d migrations"]);
    assert_eq!(taken_away, Vec::<String>::new());
}

#[test]
fn condition_given_to_a_waiting_step_is_checked_when_the_task_reaches_it() {
    let mut task = task_on_its_second_step();
    give_the_next_step_a_condition(&mut task);

    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);

    assert_eq!(
        task.only_effect(),
        Effect::CheckCondition {
            step: "polish".to_owned(),
            commands: owned(&["make changed"]),
        }
    );
}

#[test]
fn removed_steps_are_never_entered_and_the_task_closes_after_the_current_one() {
    let mut task = task_on_its_second_step();
    remove_the_step(&mut task, "polish");
    remove_the_step(&mut task, "docs");

    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(ready_branch());
    task.finish_the_gate(true);
    let events = task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &[]);

    assert!(
        kinds(&events)
            .iter()
            .any(|kind| matches!(kind, EventKind::TaskClosed { .. })),
        "{events:?}"
    );
}

#[test]
fn steps_already_reached_keep_their_places_and_the_refusal_names_the_step_and_the_field() {
    let mut task = task_on_its_second_step();
    let state_before = task.state().clone();
    let printed = printed_plan_of(&task);
    let (head, steps) = parts_of(&printed);
    let [plan, implement, polish, docs] = steps[..] else {
        panic!("{printed}");
    };
    let stays_in_its_place = |step: &str| TaskCommandRefusal::StepStaysInItsPlace {
        task: TASK_NUMBER,
        step: step.to_owned(),
    };

    for (changed_plan, refusal) in [
        (
            printed.replace("Составь план.", "Составь другой план."),
            TaskCommandRefusal::FinishedStepCannotChange {
                task: TASK_NUMBER,
                step: "plan".to_owned(),
                field: "instruction",
            },
        ),
        (
            printed.replace(
                "id = \"plan\"\n",
                "id = \"plan\"\nwhen = [\"make changed\"]\n",
            ),
            TaskCommandRefusal::FinishedStepCannotChange {
                task: TASK_NUMBER,
                step: "plan".to_owned(),
                field: "when",
            },
        ),
        (
            joined(head, &[implement, polish, docs]),
            stays_in_its_place("plan"),
        ),
        (
            joined(head, &[plan, polish, implement, docs]),
            stays_in_its_place("implement"),
        ),
        (joined(head, &[plan]), stays_in_its_place("implement")),
    ] {
        let answer = change_steps(&mut task, &changed_plan);

        assert_eq!(answer, Err(refusal), "{changed_plan}");
    }
    assert_eq!(task.state(), &state_before);
}

#[test]
fn current_step_keeps_its_instruction_role_mode_condition_and_approval() {
    let mut task = task_before_its_first_turn(APPROVED_GATE);
    let state_before = task.state().clone();

    for (before, after, field) in [
        ("\"Реализуй.\"", "\"Реализуй иначе.\"", "instruction"),
        ("role = \"implement\"", "role = \"review\"", "role"),
        ("mode = \"auto\"", "mode = \"dialog\"", "mode"),
        (
            "mode = \"auto\"",
            "mode = \"auto\"\nwhen = [\"make changed\"]",
            "when",
        ),
        ("approve = true\n", "", "approve"),
        (
            "approve = true",
            "approve = true\nmax_returns = 4",
            "max_returns",
        ),
    ] {
        let plan = plan_with(&task, before, after);

        let answer = change_steps(&mut task, &plan);

        assert_eq!(
            answer,
            Err(TaskCommandRefusal::CurrentStepCannotChange {
                task: TASK_NUMBER,
                step: "implement".to_owned(),
                field,
            })
        );
    }
    assert_eq!(task.state(), &state_before);
}

#[test]
fn plan_printed_before_the_task_went_ahead_is_still_taken() {
    let mut task = task_before_its_first_turn(FOUR_STEPS);
    let printed_on_the_first_step = printed_plan_of(&task);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    change_steps(
        &mut task,
        &printed_on_the_first_step.replace("Опиши.", "Опиши коротко."),
    )
    .unwrap();

    assert_eq!(current_step_of(&task), "implement");
    assert_eq!(task.state().steps()[3].instruction, "Опиши коротко.");
}

#[test]
fn second_change_made_from_the_same_print_is_refused() {
    let mut task = task_on_its_second_step();
    let first_change = plan_with(&task, "Опиши.", "Опиши коротко.");
    let second_change = plan_with(&task, "Доделай.", "Доделай быстро.");

    change_steps(&mut task, &first_change).unwrap();
    let answer = change_steps(&mut task, &second_change);

    assert_eq!(
        answer,
        Err(TaskCommandRefusal::StepPlanIsOutdated { task: TASK_NUMBER })
    );
    assert_eq!(task.state().steps()[2].instruction, "Доделай.");
    assert_eq!(
        task.state().step_plan().revision,
        number_of_the_last_change(&task.events())
    );

    replace_in_the_plan(&mut task, "Доделай.", "Доделай быстро.");

    assert_eq!(task.state().steps()[2].instruction, "Доделай быстро.");
    assert_eq!(task.state().steps()[3].instruction, "Опиши коротко.");
}

#[test]
fn plan_is_checked_by_the_rules_of_a_template() {
    let task = task_on_its_second_step();
    let printed = printed_plan_of(&task);
    let review = |fields: &str| {
        format!("{printed}\n[[step]]\nid = \"review\"\ninstruction = \"Проверь.\"\n{fields}")
    };

    for (plan, field, problem) in [
        (
            review("role = \"tester\"\n"),
            "step[5].role",
            "names role `tester`",
        ),
        (
            printed.replace("id = \"docs\"", "id = \"plan\""),
            "step[4].id",
            "repeats the id `plan`",
        ),
        (
            plan_without_the_step(&review("approve = true\non_fail = \"polish\"\n"), "polish"),
            "step[4].on_fail",
            "names `polish`, which is not an earlier step",
        ),
        (
            review("max_attempts = 0\n"),
            "step[5].max_attempts",
            "a whole number from 1",
        ),
        (review("gates = []\n"), "step[5].gates", "is not known"),
        (
            review("base_gate = false\n"),
            "step[5].base_gate",
            "the base gate was set when the task was created",
        ),
        (
            printed.replace("revision = 1\n", ""),
            "revision",
            "is required",
        ),
        (
            printed.replace("revision = 1\n", "revision = -1\n"),
            "revision",
            "the number printed with the plan",
        ),
    ] {
        let refusal = read_plan(&task, &plan, Path::new("/plans/plan.toml"))
            .unwrap_err()
            .to_string();

        assert!(
            refusal.contains(&format!("field `{field}` of /plans/plan.toml"))
                && refusal.contains(problem),
            "{refusal}"
        );
    }
}

#[test]
fn instruction_file_is_looked_for_next_to_the_plan() {
    let mut task = task_on_its_second_step();
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("docs.md"), "Опиши подробно.\n").unwrap();
    let text = plan_with(&task, "\"Опиши.\"", "\"docs.md\"");

    let plan = read_plan(&task, &text, &directory.path().join("plan.toml")).unwrap();
    let without_the_file = read_plan(&task, &text, Path::new("/plans/plan.toml"))
        .unwrap_err()
        .to_string();
    task.handle(TaskCommand::ChangeSteps(plan));

    assert_eq!(task.state().steps()[3].instruction, "Опиши подробно.\n");
    assert!(
        without_the_file.contains("points to /plans/docs.md"),
        "{without_the_file}"
    );
}

#[test]
fn base_gate_stays_as_the_task_was_created_with() {
    let mut task = TaskInJournal::created_from(
        r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
"#,
    );
    task.prepare_the_copy_made_from(Some(MAIN_BRANCH), BRANCH);

    replace_in_the_plan(&mut task, "\"make test\"", "\"make all\"");

    assert_eq!(
        task.only_effect(),
        Effect::RunBaseGate {
            commands: owned(&["make test"]),
        }
    );
}

#[test]
fn closed_task_takes_no_plan() {
    let mut task = task_on_its_second_step();
    let printed = printed_plan_of(&task);
    task.handle(TaskCommand::Abandon);

    let answer = change_steps(&mut task, &printed);

    assert_eq!(
        answer,
        Err(TaskCommandRefusal::TaskClosed { task: TASK_NUMBER })
    );
}

#[test]
fn step_added_during_the_approval_of_the_last_one_repeats_its_checks_without_the_gate() {
    let mut task = task_waiting_for_the_approval_of_its_last_step();

    add_a_step(&mut task);
    let check = task.only_effect();
    task.finish_the_branch_check(ready_branch());

    assert_eq!(check, check_of_the_branch());
    assert!(asks_for_the_approval(&task));

    let events = task.handle(TaskCommand::ApproveStep);

    assert!(kinds(&events).contains(&EventKind::StepPassed));
    assert_eq!(current_step_of(&task), "extra");
}

#[test]
fn step_that_became_the_last_during_its_approval_leaves_a_ready_branch() {
    let mut task = task_waiting_for_the_approval_before_its_last_step();

    remove_the_step(&mut task, "polish");
    let check = task.only_effect();
    task.finish_the_branch_check(ready_branch());
    task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &["src/cursor.rs"]);

    assert_eq!(check, check_of_the_branch());
    let prompt = task.render(&task.due_prompt());
    assert!(prompt.contains("- src/cursor.rs"), "{prompt}");

    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(ready_branch());

    assert_eq!(task.only_effect(), gate_of(2, &["make test"]));
}

#[test]
fn gate_runs_again_only_after_the_sync_that_the_new_last_step_needed() {
    let mut task = task_waiting_for_the_approval_before_its_last_step();
    remove_the_step(&mut task, "polish");

    task.finish_the_branch_check(branch_behind());
    task.finish_the_sync(FinishedSync::Synchronized {
        commit: "decade".to_owned(),
    });
    task.finish_the_branch_check(ready_branch());

    assert_eq!(task.only_effect(), gate_of(2, &["make test"]));

    task.finish_the_gate(true);
    task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &[]);

    assert!(asks_for_the_approval(&task));
}

#[test]
fn step_that_became_the_last_during_its_gate_checks_the_branch_after_the_green_gate() {
    let mut task = task_with_the_config(COUNTED_TESTS, APPROVED_GATE_BEFORE_THE_LAST_STEP);
    task.count_the_tests(10);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(ready_branch());

    remove_the_step(&mut task, "polish");
    let gate = task.only_effect();
    task.finish_the_gate(true);
    task.count_the_tests(7);
    let check = task.only_effect();
    task.finish_the_branch_check(ready_branch());
    task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &[]);

    assert_eq!(gate, gate_of(1, &["make test"]));
    assert_eq!(check, check_of_the_branch());
    assert!(asks_for_the_approval(&task));
    let item = task.only_attention_item();
    let question = &item.matter.decision_point().unwrap().question;
    assert!(question.contains('7'), "{question}");
}

#[test]
fn red_gate_of_the_new_last_step_leaves_the_branch_check_to_the_next_attempt() {
    let mut task = task_before_its_first_turn(APPROVED_GATE_BEFORE_THE_LAST_STEP);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(ready_branch());
    remove_the_step(&mut task, "polish");
    task.finish_the_gate(false);

    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(ready_branch());
    task.finish_the_gate(true);
    task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &[]);

    assert!(asks_for_the_approval(&task));
}

#[test]
fn step_that_is_no_longer_the_last_does_not_answer_for_its_branch() {
    let mut task = task_before_its_first_turn(THREE_ATTEMPTS);
    let uncommitted = CheckedBranch {
        uncommitted: owned(&["src/cursor.rs"]),
        ..ready_branch()
    };
    for _ in 0..3 {
        task.run_a_turn_with_the_ready_signal_of_the_agent();
        task.finish_the_branch_check(uncommitted.clone());
    }
    let question_before = task.only_attention_item().matter.reason();

    add_a_step(&mut task);

    assert_eq!(question_before, AttentionReason::BranchNotReady);
    assert_eq!(task.state().attention_items(), []);
    assert_eq!(task.only_effect(), gate_of(1, &["make test"]));
}

#[test]
fn step_added_after_a_skipped_last_one_lets_the_skip_go_on_at_once() {
    let mut task = task_with_the_config(PROTECTED_TESTS, THREE_ATTEMPTS);
    task.save_a_checkpoint("a000000000000000000000000000000000000000");
    task.handle(TaskCommand::LeaveStep(StepLeave::Skip));
    let check_before_the_skip = task.only_effect();

    let events = add_a_step(&mut task);

    assert_eq!(check_before_the_skip, check_of_the_branch());
    assert_eq!(
        events[1..],
        [
            EventKind::StepSkipped {
                unmet_condition: None
            },
            EventKind::StepEntered
        ]
    );
    assert_eq!(current_step_of(&task), "extra");
}

#[test]
fn gate_changed_during_a_turn_runs_after_it() {
    let mut task = task_on_its_second_step();
    let turn = task.start_the_due_turn();

    replace_in_the_plan(&mut task, "\"make test\"", "\"make all\", \"make lint\"");
    task.handle(TaskCommand::SignalReady(ReadySignal::FromAgent { turn }));
    task.end_turn(turn);

    assert_eq!(task.only_effect(), gate_of(1, &["make all", "make lint"]));
}

#[test]
fn gate_changed_on_a_pause_before_it_began_keeps_its_attempt() {
    let mut task = task_on_its_second_step();
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.handle(TaskCommand::Pause);

    replace_in_the_plan(&mut task, "\"make test\"", "\"make all\"");

    assert_eq!(task.only_effect(), gate_of(1, &["make all"]));
    assert!(task.state().is_paused());
}

#[test]
fn gate_removed_before_it_began_lets_the_step_pass() {
    let mut task = task_on_its_second_step();
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    let events = replace_in_the_plan(&mut task, "\"make test\"", "");

    assert_eq!(events[1..], [EventKind::StepPassed, EventKind::StepEntered]);
    assert_eq!(current_step_of(&task), "polish");
}

#[test]
fn quick_check_changed_before_it_began_runs_with_the_new_commands_or_not_at_all() {
    let mut task = task_before_its_first_turn(QUICK_CHECK_BEFORE_THE_GATE);
    let turn = task.start_the_due_turn();
    task.end_turn(turn);

    replace_in_the_plan(&mut task, "\"make quick\"", "\"make check\"");
    let changed_check = task.only_effect();
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));
    replace_in_the_plan(&mut task, "\"make check\"", "");

    assert_eq!(
        changed_check,
        Effect::RunQuickCheck {
            step: "implement".to_owned(),
            turn,
            commands: owned(&["make check"]),
        }
    );
    assert_eq!(task.only_effect(), check_of_the_branch());
}

#[test]
fn gate_changed_after_it_passed_runs_again_and_costs_no_attempt() {
    let mut task = task_waiting_for_the_approval_of_its_last_step();

    replace_in_the_plan(&mut task, "\"make test\"", "\"make all\"");

    assert_eq!(task.only_effect(), gate_of(2, &["make all"]));
    assert_eq!(task.state().attention_items(), []);

    task.finish_the_gate(false);

    assert!(!stands_at_the_ceiling(&task));
    assert!(matches!(task.only_effect(), Effect::StartTurn { .. }));

    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(ready_branch());
    task.finish_the_gate(false);

    assert!(stands_at_the_ceiling(&task));
}

#[test]
fn step_without_a_gate_that_was_given_one_runs_its_first_attempt() {
    let mut task = task_before_its_first_turn(APPROVAL_WITHOUT_A_GATE);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(ready_branch());
    task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &[]);

    replace_in_the_plan(&mut task, "gate = []", "gate = [\"make test\"]");

    assert_eq!(task.only_effect(), gate_of(1, &["make test"]));
}

#[test]
fn gate_removed_after_it_passed_leaves_the_question_to_the_human_open() {
    let mut task = task_waiting_for_the_approval_of_its_last_step();
    let question = task.only_attention_item().number;

    let events = replace_in_the_plan(&mut task, "\"make test\"", "");

    assert_eq!(events.len(), 1, "{events:?}");
    assert!(asks_for_the_approval(&task));
    assert_eq!(task.only_attention_item().number, question);
}

#[test]
fn gate_changed_during_the_check_after_the_approval_runs_and_the_work_is_approved_again() {
    let mut task = task_waiting_for_the_approval_of_its_last_step();
    task.handle(TaskCommand::ApproveStep);
    let check_after_the_approval = task.only_effect();

    replace_in_the_plan(&mut task, "\"make test\"", "\"make all\"");
    task.finish_the_branch_check(ready_branch());

    assert_eq!(check_after_the_approval, check_of_the_branch());
    assert_eq!(task.only_effect(), gate_of(2, &["make all"]));

    task.finish_the_gate(true);
    task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &[]);

    assert!(asks_for_the_approval(&task));
}

#[test]
fn step_added_during_the_check_after_the_approval_lets_the_approved_step_pass() {
    let mut task = task_waiting_for_the_approval_of_its_last_step();
    task.handle(TaskCommand::ApproveStep);

    let events = add_a_step(&mut task);

    assert_eq!(events[1..], [EventKind::StepPassed, EventKind::StepEntered]);
    assert_eq!(current_step_of(&task), "extra");
}

#[test]
fn gate_and_the_last_step_changed_at_once_run_the_gate_first_and_the_branch_check_then() {
    let mut task = task_waiting_for_the_approval_before_its_last_step();
    let plan = plan_without_the_step(&plan_with(&task, "\"make test\"", "\"make all\""), "polish");

    change_steps(&mut task, &plan).unwrap();
    let gate = task.only_effect();
    task.finish_the_gate(true);

    assert_eq!(gate, gate_of(2, &["make all"]));
    assert_eq!(task.only_effect(), check_of_the_branch());
}

#[test]
fn raised_limit_leaves_the_step_at_the_ceiling_and_the_answer_gives_the_difference() {
    let mut task = task_at_its_attempt_ceiling();

    let events = replace_in_the_plan(&mut task, "max_attempts = 3", "max_attempts = 4");
    let item = task.only_attention_item();
    let more_attempts = &item.matter.decision_point().unwrap().options[0];

    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(more_attempts.id, DecisionOption::CONTINUE);
    assert_eq!(more_attempts.label, "Allow more attempts: 1");

    task.answer(item.number, DecisionOption::CONTINUE);
    fail_the_gate_after_a_turn(&mut task);

    assert_eq!(task.state().attempt(), Some(4));
    assert!(stands_at_the_ceiling(&task));
}

#[test]
fn ready_signal_after_a_raised_limit_runs_the_gate_and_leaves_the_rest_of_the_attempts() {
    let mut task = task_at_its_attempt_ceiling();
    replace_in_the_plan(&mut task, "max_attempts = 3", "max_attempts = 5");

    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));
    task.finish_the_branch_check(ready_branch());
    let gate = task.only_effect();
    task.finish_the_gate(false);

    assert_eq!(gate, gate_of(4, &["make test"]));
    assert!(!stands_at_the_ceiling(&task));
}

#[test]
fn lowered_limit_does_not_go_below_the_attempt_that_has_begun() {
    let mut task = task_before_its_first_turn(THREE_ATTEMPTS);
    fail_the_gate_after_a_turn(&mut task);

    replace_in_the_plan(&mut task, "max_attempts = 3", "max_attempts = 1");
    fail_the_gate_after_a_turn(&mut task);

    assert_eq!(task.state().attempt(), Some(2));
    assert!(stands_at_the_ceiling(&task));

    let mut task = task_at_its_attempt_ceiling();
    replace_in_the_plan(&mut task, "max_attempts = 3", "max_attempts = 2");

    let item = task.only_attention_item();
    task.answer(item.number, DecisionOption::CONTINUE);
    fail_the_gate_after_a_turn(&mut task);
    fail_the_gate_after_a_turn(&mut task);

    assert_eq!(task.state().attempt(), Some(5));
    assert!(stands_at_the_ceiling(&task));
}

#[test]
fn limit_raised_in_the_middle_of_the_visit_gives_the_difference() {
    let mut task = task_before_its_first_turn(THREE_ATTEMPTS);
    fail_the_gate_after_a_turn(&mut task);

    replace_in_the_plan(&mut task, "max_attempts = 3", "max_attempts = 4");
    fail_the_gate_after_a_turn(&mut task);
    fail_the_gate_after_a_turn(&mut task);
    let stands_after_three_attempts = stands_at_the_ceiling(&task);
    fail_the_gate_after_a_turn(&mut task);

    assert!(!stands_after_three_attempts);
    assert!(stands_at_the_ceiling(&task));
}

#[test]
fn limit_raised_after_it_was_lowered_is_counted_from_the_attempt_that_had_begun() {
    let mut task = task_before_its_first_turn(THREE_ATTEMPTS);
    fail_the_gate_after_a_turn(&mut task);

    replace_in_the_plan(&mut task, "max_attempts = 3", "max_attempts = 1");
    replace_in_the_plan(&mut task, "max_attempts = 1", "max_attempts = 2");
    fail_the_gate_after_a_turn(&mut task);
    let stands_after_the_second_attempt = stands_at_the_ceiling(&task);
    fail_the_gate_after_a_turn(&mut task);

    assert!(!stands_after_the_second_attempt);
    assert_eq!(task.state().attempt(), Some(3));
    assert!(stands_at_the_ceiling(&task));
}
