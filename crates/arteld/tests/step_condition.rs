mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;
use std::path::PathBuf;

use artel_proto::{
    CheckKind, ChosenAnswer, ConditionState, Event, EventKind, OperatorClient, ShownTask,
    StepProgress, TaskAddress, TaskOutcome,
};
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, only_attention_item, soon,
    step_of,
};
use task_stage::{
    SCRIPTED_AGENT, TaskStage, events_named, name_of, names_of, process_is_alive, wait_until,
};

type ShownConditions<'shown> = Vec<(&'shown str, ConditionState, Vec<&'shown str>)>;

fn stage() -> TaskStage {
    TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "three_turns")
}

fn stage_with(steps: &str) -> TaskStage {
    let stage = stage();
    stage.write_workflow("feature", steps);
    stage
}

fn step(id: &str, condition: &[&str]) -> String {
    format!("[[step]]\nid = {id:?}\ninstruction = \"Do the {id}.\"\nwhen = {condition:?}\n\n")
}

fn step_without_a_condition(id: &str) -> String {
    step(id, &[])
}

fn answer(option: &str) -> ChosenAnswer {
    ChosenAnswer::Option(option.to_owned())
}

fn marker_of(stage: &TaskStage) -> PathBuf {
    stage.root().join("condition-may-pass")
}

fn pid_file_of_the_child(stage: &TaskStage) -> PathBuf {
    stage.root().join("condition-child.pid")
}

fn command_that_hangs_with_its_child(stage: &TaskStage) -> String {
    format!(
        "test -f {} || bash -c 'set -m; sleep 300 & echo $! > {}; wait'",
        marker_of(stage).display(),
        pid_file_of_the_child(stage).display()
    )
}

fn stage_with_a_hanging_condition(steps_after_it: &str) -> (TaskStage, String) {
    let stage = stage();
    let hanging_command = command_that_hangs_with_its_child(&stage);
    stage.write_workflow(
        "feature",
        &format!(
            "{}{steps_after_it}",
            step("migrate", &["true", &hanging_command])
        ),
    );
    (stage, hanging_command)
}

fn pid_of_the_hanging_command(events: &[Event]) -> Option<u32> {
    events
        .iter()
        .find_map(|event| match &event.occurrence.kind {
            EventKind::CheckCommandStarted { command, pid, .. }
                if command.contains("condition-child.pid") =>
            {
                Some(*pid)
            }
            _ => None,
        })
}

fn shell_and_child_of_the_hanging_command(stage: &TaskStage) -> [u32; 2] {
    let pid_file = pid_file_of_the_child(stage);
    wait_until("the condition to start its child", || {
        fs::read_to_string(&pid_file).is_ok_and(|written| written.ends_with('\n'))
    });
    let child = fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let events = stage.events_when("the start of the hanging command", |events| {
        pid_of_the_hanging_command(events).is_some()
    });
    [pid_of_the_hanging_command(&events).unwrap(), child]
}

async fn task_with_the_hanging_condition_running(
    stage: &TaskStage,
) -> (OperatorClient, TaskAddress, [u32; 2]) {
    let mut client = client_with_the_project(stage).await;
    let task = created_task(&mut client, "feature").await;
    let processes = shell_and_child_of_the_hanging_command(stage);
    assert!(processes.into_iter().all(process_is_alive));
    (client, task, processes)
}

fn wait_for_the_end_of(processes: [u32; 2]) {
    wait_until("the processes of the condition to end", || {
        !processes.into_iter().any(process_is_alive)
    });
}

fn started_commands(events: &[Event]) -> Vec<(&str, Option<&str>)> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::CheckCommandStarted {
                check: CheckKind::Condition,
                command,
                ..
            } => Some((command.as_str(), event.occurrence.step.as_deref())),
            _ => None,
        })
        .collect()
}

fn finished_commands(events: &[Event]) -> Vec<(&str, Option<i32>, bool)> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::CheckCommandFinished {
                check: CheckKind::Condition,
                command,
                exit_code,
                timed_out,
                ..
            } => Some((command.as_str(), *exit_code, *timed_out)),
            _ => None,
        })
        .collect()
}

fn results_of_the_condition(events: &[Event]) -> Vec<(bool, Option<&str>)> {
    events
        .iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::CheckFinished {
                check: CheckKind::Condition,
                passed,
            } => Some((passed, event.occurrence.step.as_deref())),
            _ => None,
        })
        .collect()
}

fn conditions_of(shown: &ShownTask) -> ShownConditions<'_> {
    shown
        .steps
        .iter()
        .filter_map(|step| {
            step.condition.as_ref().map(|condition| {
                (
                    step.id.as_str(),
                    condition.state,
                    condition.commands.iter().map(String::as_str).collect(),
                )
            })
        })
        .collect()
}

async fn shown_task(client: &mut OperatorClient, task: &TaskAddress) -> ShownTask {
    soon(client.show_task(task)).await.unwrap()
}

#[tokio::test]
async fn commands_run_in_the_working_copy_and_decide_whether_the_step_runs() {
    let stage = stage();
    let place_of_the_command = stage.root().join("place-of-the-command");
    let command_that_tells_its_place = format!("pwd -P > {}", place_of_the_command.display());
    stage.commit_into_repository("schema.sql", "create table feed ();\n");
    stage.write_workflow(
        "feature",
        &[
            step(
                "migrate",
                &["test -f schema.sql", "test -d migrations", "exit 5"],
            ),
            step(
                "implement",
                &[&command_that_tells_its_place, "test -f schema.sql"],
            ),
            step("document", &["test -d docs", "test -d site"]),
            step_without_a_condition("review"),
        ]
        .concat(),
    );
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "no_ready_signal");
    let shown = shown_task(&mut client, &task).await;

    assert_eq!(
        finished_commands(&events),
        [
            ("test -f schema.sql", Some(0), false),
            ("test -d migrations", Some(1), false),
            (&command_that_tells_its_place, Some(0), false),
            ("test -f schema.sql", Some(0), false),
        ]
    );
    assert_eq!(
        results_of_the_condition(&events),
        [(false, Some("migrate")), (true, Some("implement"))]
    );
    let [step_skipped] = events_named(&events, "step_skipped")[..] else {
        panic!("one step was skipped: {:#?}", names_of(&events));
    };
    assert_eq!(
        step_skipped.occurrence.kind,
        EventKind::StepSkipped {
            unmet_condition: Some("test -d migrations".to_owned())
        }
    );
    assert_eq!(
        fs::read_to_string(&place_of_the_command).unwrap().trim(),
        fs::canonicalize(stage.copy_directory())
            .unwrap()
            .to_str()
            .unwrap()
    );
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 1),
        "The harness skipped step `migrate`: its condition `test -d migrations` was not met.\n\n\
         Task: Add the cursor\n\nDo the implement."
    );
    assert_eq!(
        conditions_of(&shown),
        [
            (
                "migrate",
                ConditionState::NotMet,
                vec!["test -d migrations"]
            ),
            (
                "implement",
                ConditionState::Met,
                vec![command_that_tells_its_place.as_str(), "test -f schema.sql"]
            ),
            (
                "document",
                ConditionState::NotChecked,
                vec!["test -d docs", "test -d site"]
            ),
        ]
    );
    assert_eq!(shown.steps[0].progress, StepProgress::Skipped);
    assert_eq!(shown.steps[3].condition, None);
}

#[tokio::test]
async fn command_that_is_not_found_waits_for_the_human_with_the_end_of_its_output() {
    let stage = stage_with(&step(
        "migrate",
        &["true", "echo first; echo second; needs-migration"],
    ));
    stage.write_project_config("[gate]\noutput_tail = 2\n");
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    let events_until_the_question = stage.events_with_attention(1, "condition_unknown");
    let item = only_attention_item(&mut client).await;
    let shown_at_the_question = shown_task(&mut client, &task).await;
    soon(client.answer_attention(&task, item.number, answer("continue")))
        .await
        .unwrap();
    let events = stage.events_with(1, "turn_ended");
    let shown_after_the_answer = shown_task(&mut client, &task).await;

    assert!(events_named(&events_until_the_question, "agent_started").is_empty());
    assert_eq!(
        item.question,
        "It is unknown whether the condition of step `migrate` is met: \
         `echo first; echo second; needs-migration` exited with code 127. \
         Run the step, check again or abandon the task? \
         To skip the step, use `artel task skip`."
    );
    let output = item.output.unwrap();
    let [line_before_the_failure, failure] = output.lines().collect::<Vec<_>>()[..] else {
        panic!("the tail holds two lines: {output}");
    };
    assert_eq!(line_before_the_failure, "second");
    assert!(
        failure.contains("needs-migration") && failure.contains("not found"),
        "{failure}"
    );
    let unknown = [(
        "migrate",
        ConditionState::Unknown,
        vec!["echo first; echo second; needs-migration"],
    )];
    assert_eq!(conditions_of(&shown_at_the_question), unknown);
    assert_eq!(conditions_of(&shown_after_the_answer), unknown);
    assert_eq!(started_commands(&events).len(), 2);
    assert_eq!(events_named(&events, "turn_started").len(), 1);
}

#[tokio::test]
async fn limit_of_the_project_counts_for_each_command_and_leaves_no_process_behind() {
    let stage = stage();
    let hanging_command = command_that_hangs_with_its_child(&stage);
    stage.write_workflow(
        "feature",
        &format!(
            "{}gate = [\"true\"]\ntimeout = \"1h\"\nbase_gate = false\n",
            step("migrate", &["sleep 2.5", "sleep 2.5", &hanging_command])
        ),
    );
    stage.write_project_config("[gate]\ntimeout = \"4s\"\n");
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "condition_unknown");
    let processes = shell_and_child_of_the_hanging_command(&stage);
    let item = only_attention_item(&mut client).await;

    assert_eq!(
        finished_commands(&events),
        [
            ("sleep 2.5", Some(0), false),
            ("sleep 2.5", Some(0), false),
            (&hanging_command, None, true),
        ]
    );
    wait_for_the_end_of(processes);
    assert!(
        item.question
            .contains("was stopped because it ran longer than its time limit"),
        "{}",
        item.question
    );
}

#[tokio::test]
async fn check_interrupted_by_the_restart_ends_its_processes_and_starts_over() {
    let (mut stage, hanging_command) = stage_with_a_hanging_condition("");
    let (client, _, processes) = task_with_the_hanging_condition_running(&stage).await;
    drop(client);

    stage.kill_daemon();
    assert!(processes.into_iter().all(process_is_alive));
    fs::write(marker_of(&stage), "").unwrap();
    stage.start_daemon_again();
    let events = stage.events_with(1, "turn_ended");

    wait_for_the_end_of(processes);
    assert_eq!(
        started_commands(&events),
        [
            ("true", Some("migrate")),
            (&hanging_command, Some("migrate")),
            ("true", Some("migrate")),
            (&hanging_command, Some("migrate")),
        ]
    );
    assert_eq!(results_of_the_condition(&events), [(true, Some("migrate"))]);
}

#[tokio::test]
async fn check_interrupted_on_pause_waits_unchecked_until_the_task_is_resumed() {
    let (mut stage, hanging_command) = stage_with_a_hanging_condition("");
    let (mut client, task, processes) = task_with_the_hanging_condition_running(&stage).await;
    let shown_during_the_check = shown_task(&mut client, &task).await;
    soon(client.pause_task(&task)).await.unwrap();
    drop(client);

    stage.kill_daemon();
    fs::write(marker_of(&stage), "").unwrap();
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    wait_for_the_end_of(processes);
    let shown_on_pause = shown_task(&mut client, &task).await;
    let commands_before_the_end_of_the_pause = started_commands(&stage.events()).len();
    soon(client.resume_task(&task)).await.unwrap();
    stage.events_with(1, "turn_ended");
    let shown_after_the_check = shown_task(&mut client, &task).await;

    let in_state = |state| vec![("migrate", state, vec!["true", hanging_command.as_str()])];
    assert_eq!(
        conditions_of(&shown_during_the_check),
        in_state(ConditionState::Running)
    );
    assert_eq!(
        conditions_of(&shown_on_pause),
        in_state(ConditionState::NotChecked)
    );
    assert_eq!(commands_before_the_end_of_the_pause, 2);
    assert_eq!(
        conditions_of(&shown_after_the_check),
        in_state(ConditionState::Met)
    );
}

#[tokio::test]
async fn result_of_a_stopped_check_moves_nothing_and_a_repeated_one_decides() {
    let (stage, hanging_command) = stage_with_a_hanging_condition("");
    let (mut client, task, processes) = task_with_the_hanging_condition_running(&stage).await;

    soon(client.stop_task(&task)).await.unwrap();
    let events_after_the_stop = stage.events_with(1, "check_finished");
    wait_for_the_end_of(processes);
    let item = only_attention_item(&mut client).await;
    let shown_after_the_stop = shown_task(&mut client, &task).await;
    fs::write(marker_of(&stage), "").unwrap();
    soon(client.answer_attention(&task, item.number, answer("retry")))
        .await
        .unwrap();
    let events = stage.events_with(1, "turn_ended");
    let shown_after_the_repeated_check = shown_task(&mut client, &task).await;

    let cancelled = events_after_the_stop
        .iter()
        .position(|event| name_of(event) == "check_cancelled")
        .unwrap();
    let after_the_stop: Vec<(String, Option<&str>)> = events_after_the_stop[cancelled..]
        .iter()
        .map(|event| (name_of(event), event.occurrence.step.as_deref()))
        .collect();
    assert_eq!(
        after_the_stop,
        [
            ("check_cancelled".to_owned(), Some("migrate")),
            ("attention_raised".to_owned(), Some("migrate")),
            ("check_command_finished".to_owned(), None),
            ("check_finished".to_owned(), None),
        ]
    );
    assert!(
        item.question.contains("the human stopped the check"),
        "{}",
        item.question
    );
    let in_state = |state| vec![("migrate", state, vec!["true", hanging_command.as_str()])];
    assert_eq!(
        conditions_of(&shown_after_the_stop),
        in_state(ConditionState::Unknown)
    );
    assert_eq!(started_commands(&events).len(), 4);
    assert_eq!(
        results_of_the_condition(&events),
        [(false, None), (true, Some("migrate"))]
    );
    assert_eq!(
        conditions_of(&shown_after_the_repeated_check),
        in_state(ConditionState::Met)
    );
}

#[tokio::test]
async fn step_skipped_by_the_human_during_its_check_gives_way_to_the_check_of_the_next_one() {
    let (stage, hanging_command) =
        stage_with_a_hanging_condition(&step("implement", &["test -d ."]));
    let (mut client, task, processes) = task_with_the_hanging_condition_running(&stage).await;

    soon(client.skip_step(&task)).await.unwrap();
    let events = stage.events_with(1, "turn_ended");
    let shown = shown_task(&mut client, &task).await;

    wait_for_the_end_of(processes);
    assert_eq!(
        started_commands(&events)[2..],
        [("test -d .", Some("implement"))]
    );
    assert_eq!(shown.steps[0].progress, StepProgress::Skipped);
    assert_eq!(
        conditions_of(&shown),
        [
            (
                "migrate",
                ConditionState::Unknown,
                vec!["true", hanging_command.as_str()]
            ),
            ("implement", ConditionState::Met, vec!["test -d ."]),
        ]
    );
}

#[tokio::test]
async fn returned_step_and_the_ones_after_it_are_unchecked_again() {
    let stage = stage_with(
        &[
            step("migrate", &["test -d migrations"]),
            step("implement", &["test -d migrations"]),
            step("review", &["test -d ."]),
        ]
        .concat(),
    );
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");

    let returned = soon(client.return_to_step(&task, "implement", None))
        .await
        .unwrap();
    stage.events_with_attention(2, "no_ready_signal");
    let shown = shown_task(&mut client, &task).await;

    assert_eq!(step_of(&returned), Some("implement"));
    assert_eq!(
        conditions_of(&shown),
        [
            (
                "migrate",
                ConditionState::NotMet,
                vec!["test -d migrations"]
            ),
            (
                "implement",
                ConditionState::NotChecked,
                vec!["test -d migrations"]
            ),
            ("review", ConditionState::NotChecked, vec!["test -d ."]),
        ]
    );
}

#[tokio::test]
async fn abandoned_task_ends_the_processes_of_its_check() {
    let (stage, hanging_command) = stage_with_a_hanging_condition("");
    let (mut client, task, processes) = task_with_the_hanging_condition_running(&stage).await;

    let abandoned = soon(client.abandon_task(&task)).await.unwrap();
    let shown = shown_task(&mut client, &task).await;

    assert_eq!(abandoned.outcome, Some(TaskOutcome::Abandoned));
    wait_for_the_end_of(processes);
    assert_eq!(
        conditions_of(&shown),
        [(
            "migrate",
            ConditionState::NotChecked,
            vec!["true", hanging_command.as_str()]
        )]
    );
    let events = stage.events_with(1, "copy_script_finished");
    assert!(events_named(&events, "agent_started").is_empty());
}
