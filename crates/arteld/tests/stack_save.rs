mod daemon_stage;
mod task_client;
mod task_stage;

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use artel_proto::{
    CheckKind, ChosenAnswer, CopyScript, Event, EventKind, OperatorClient, RestorePoint,
    ReviewRemark, TaskAddress,
};
use daemon_stage::write;
use task_client::{
    accept_the_changed_files, client_with_the_project, created_task, only_attention_item,
    refusal_of, soon,
};
use task_stage::{PROJECT, TaskStage, events_named, process_is_alive, wait_until};

const TWO_STEPS: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."

[[step]]
id = "polish"
instruction = "Polish the feature."
"#;

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const STEP_WITH_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["true"]
base_gate = false
"#;

const FILES_THAT_TAKE_LONG_TO_REMOVE: u32 = 5_000;

const SAVE_INTO_AN_EMPTY_FOLDER: &str =
    r#"test -z "$(ls -A "$ARTEL_STACK_STATE")" && echo saved > "$ARTEL_STACK_STATE/dump""#;

fn stage_with(steps: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "three_turns");
    stage.write_workflow("feature", steps);
    stage
}

fn stack_that_saves_by(commands: &[&str]) -> String {
    format!("[worktree]\nsnapshot = {commands:?}\nrestore = [\"true\"]\n")
}

fn states_of_the_task(stage: &TaskStage, task: u64) -> PathBuf {
    all_states(stage).join(task.to_string())
}

fn all_states(stage: &TaskStage) -> PathBuf {
    stage
        .stage
        .data_directory()
        .join("projects")
        .join(PROJECT)
        .join("worktrees")
        .join(".stack")
}

fn entries_into_steps(events: &[Event]) -> Vec<u64> {
    events_named(events, "step_entered")
        .into_iter()
        .map(|event| event.sequence_number)
        .collect()
}

fn state_saved_at(stage: &TaskStage, task: u64, entry: u64) -> PathBuf {
    states_of_the_task(stage, task).join(format!("{PROJECT}-{task}-{entry}"))
}

fn mode_of(folder: &Path) -> u32 {
    fs::metadata(folder).unwrap().permissions().mode() & 0o777
}

fn answer(option: &str) -> ChosenAnswer {
    ChosenAnswer::Option(option.to_owned())
}

fn commands_of_the_snapshots(events: &[Event]) -> Vec<(&str, Option<i32>, bool)> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::CheckCommandFinished {
                check: CheckKind::StackSnapshot,
                command,
                exit_code,
                timed_out,
                ..
            } => Some((command.as_str(), *exit_code, *timed_out)),
            _ => None,
        })
        .collect()
}

fn results_of_the_snapshots(events: &[Event]) -> Vec<(bool, Option<&str>)> {
    events
        .iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::CheckFinished {
                check: CheckKind::StackSnapshot,
                passed,
            } => Some((passed, event.occurrence.step.as_deref())),
            _ => None,
        })
        .collect()
}

fn output_of_the_teardown(stage: &TaskStage, events: &[Event]) -> Option<String> {
    let teardown = events
        .iter()
        .find(|event| {
            matches!(
                event.occurrence.kind,
                EventKind::CopyScriptFinished {
                    script: CopyScript::Teardown,
                    ..
                }
            )
        })
        .expect("the copy was folded");
    teardown.body.as_ref().map(|_| stage.body_text(teardown))
}

fn marker_of(stage: &TaskStage) -> PathBuf {
    stage.root().join("snapshot-may-pass")
}

fn command_that_hangs_with_its_child(stage: &TaskStage) -> String {
    format!(
        "test -f {} || bash -c 'set -m; sleep 300 & echo $$ $! > {}; wait'",
        marker_of(stage).display(),
        stage.root().join("snapshot.pids").display()
    )
}

fn processes_of_the_hanging_command(stage: &TaskStage) -> Vec<u32> {
    let pid_file = stage.root().join("snapshot.pids");
    wait_until("the snapshot to start its child", || {
        fs::read_to_string(&pid_file).is_ok_and(|written| written.ends_with('\n'))
    });
    stage.wait_until_the_journal_holds_the_start_of(&pid_file.display().to_string());
    fs::read_to_string(&pid_file)
        .unwrap()
        .split_whitespace()
        .map(|pid| pid.parse().unwrap())
        .collect()
}

fn wait_for_the_end_of(processes: &[u32]) {
    wait_until("the processes of the snapshot to end", || {
        !processes.iter().any(|pid| process_is_alive(*pid))
    });
}

fn stack_whose_saving_hangs(stage: &TaskStage) -> String {
    stack_that_saves_by(&[
        "touch \"$ARTEL_STACK_STATE/half\"",
        &command_that_hangs_with_its_child(stage),
    ])
}

async fn task_with_a_hanging_snapshot(
    stage: &TaskStage,
) -> (OperatorClient, TaskAddress, Vec<u32>) {
    stage.write_project_config(&stack_whose_saving_hangs(stage));
    let mut client = client_with_the_project(stage).await;
    let task = created_task(&mut client, "feature").await;
    let processes = processes_of_the_hanging_command(stage);
    (client, task, processes)
}

#[tokio::test]
async fn state_is_saved_in_a_private_folder_of_its_own_at_every_entry_into_a_step() {
    let stage = stage_with(TWO_STEPS);
    let place = stage.root().join("place-of-the-command");
    stage.write_project_config(&stack_that_saves_by(&[
        SAVE_INTO_AN_EMPTY_FOLDER,
        &format!("pwd -P >> {}", place.display()),
    ]));
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    let events_of_the_first_step = stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with_attention(2, "no_ready_signal");

    let entries = entries_into_steps(&events);
    assert_eq!(entries.len(), 2);
    for entry in &entries {
        let state = state_saved_at(&stage, task.task, *entry);
        assert_eq!(fs::read_to_string(state.join("dump")).unwrap(), "saved\n");
        assert_eq!(mode_of(&state), 0o700);
    }
    assert_eq!(mode_of(&all_states(&stage)), 0o700);
    assert_eq!(mode_of(&states_of_the_task(&stage, task.task)), 0o700);
    assert_eq!(
        results_of_the_snapshots(&events),
        [(true, Some("implement")), (true, Some("polish"))]
    );
    let first_snapshot = events_named(&events_of_the_first_step, "check_finished")[0];
    let first_turn = events_named(&events_of_the_first_step, "turn_started")[0];
    assert!(first_snapshot.sequence_number < first_turn.sequence_number);
    let copy = fs::canonicalize(stage.copy_directory()).unwrap();
    assert_eq!(
        fs::read_to_string(&place)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        [copy.to_str().unwrap(), copy.to_str().unwrap()]
    );
    let revisions_of_the_settings: BTreeSet<&Option<String>> = events
        .iter()
        .map(|event| &event.occurrence.config_revision)
        .collect();
    assert_eq!(revisions_of_the_settings.len(), 1);
}

#[tokio::test]
async fn failed_command_ends_the_list_and_the_repeated_one_begins_in_an_empty_folder() {
    let stage = stage_with(TWO_STEPS);
    let failing_command = format!(
        "echo no database; touch \"$ARTEL_STACK_STATE/half\"; test -f {}",
        marker_of(&stage).display()
    );
    stage.write_project_config(&stack_that_saves_by(&[
        SAVE_INTO_AN_EMPTY_FOLDER,
        &failing_command,
        "touch \"$ARTEL_STACK_STATE/last\"",
    ]));
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "stack_snapshot_failed");
    let item = only_attention_item(&mut client).await;
    let refusal = refusal_of(soon(client.signal_ready(&task)).await);
    write(&marker_of(&stage), "");
    soon(client.answer_attention(&task, item.number, answer("retry")))
        .await
        .unwrap();
    let events_after_the_answer = stage.events_with(1, "turn_started");

    assert_eq!(
        commands_of_the_snapshots(&events),
        [
            (SAVE_INTO_AN_EMPTY_FOLDER, Some(0), false),
            (failing_command.as_str(), Some(1), false),
        ]
    );
    assert_eq!(item.output.as_deref(), Some("no database"));
    assert!(
        item.question
            .starts_with("The state of the stack was not saved at the start of step `implement`: "),
        "{}",
        item.question
    );
    assert!(!refusal.is_empty());
    assert_eq!(commands_of_the_snapshots(&events_after_the_answer).len(), 5);
    let entry = entries_into_steps(&events)[0];
    assert_eq!(entries_into_steps(&events_after_the_answer), [entry]);
    let state = state_saved_at(&stage, task.task, entry);
    assert_eq!(fs::read_to_string(state.join("dump")).unwrap(), "saved\n");
    assert!(state.join("last").exists());
}

#[tokio::test]
async fn folder_that_cannot_be_made_is_told_to_the_human() {
    let stage = stage_with(TWO_STEPS);
    stage.write_project_config(&stack_that_saves_by(&["true"]));
    let mut client = client_with_the_project(&stage).await;
    write(&all_states(&stage), "not a folder");

    created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "stack_snapshot_failed");
    let item = only_attention_item(&mut client).await;

    assert_eq!(commands_of_the_snapshots(&events), [("true", None, false)]);
    let output = item.output.unwrap();
    assert!(
        output.contains("for the state of the stack could not be made"),
        "{output}"
    );
}

#[tokio::test]
async fn keys_taken_out_of_the_settings_stop_the_next_snapshot() {
    let stage = stage_with(TWO_STEPS);
    stage.write_project_config(&stack_that_saves_by(&["true"]));
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");

    stage.write_project_config("");
    accept_the_changed_files(&mut client).await;
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with_attention(1, "stack_snapshot_failed");
    let item = only_attention_item(&mut client).await;

    assert_eq!(
        results_of_the_snapshots(&events),
        [(true, Some("implement")), (false, Some("polish"))]
    );
    assert!(
        item.question.contains("no longer name the commands"),
        "{}",
        item.question
    );
}

#[tokio::test]
async fn limit_of_the_copy_scripts_counts_for_the_whole_list_and_leaves_no_process_behind() {
    let stage = stage_with(TWO_STEPS);
    let hanging_command = command_that_hangs_with_its_child(&stage);
    stage.write_project_config(&format!(
        "{}timeout = \"4s\"\n",
        stack_that_saves_by(&["sleep 2.5", &hanging_command])
    ));
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "stack_snapshot_failed");

    assert_eq!(
        commands_of_the_snapshots(&events),
        [
            ("sleep 2.5", Some(0), false),
            (hanging_command.as_str(), None, true),
        ]
    );
    let took = events_named(&events, "check_command_finished")
        .into_iter()
        .filter_map(|event| event.occurrence.duration_milliseconds)
        .max()
        .unwrap();
    assert!(took < 4_000, "the last command alone took {took} ms");
    wait_for_the_end_of(&processes_of_the_hanging_command(&stage));
}

#[tokio::test]
async fn snapshot_cut_by_a_restart_starts_over_in_an_empty_folder_and_leaves_no_process() {
    let mut stage = stage_with(TWO_STEPS);
    let (client, task, processes) = task_with_a_hanging_snapshot(&stage).await;
    drop(client);

    stage.kill_daemon();
    assert!(processes.iter().all(|pid| process_is_alive(*pid)));
    write(&marker_of(&stage), "");
    let entry = entries_into_steps(&stage.events())[0];
    write(&state_saved_at(&stage, task.task, entry).join("rest"), "");
    stage.start_daemon_again();
    let events = stage.events_with(1, "turn_started");

    wait_for_the_end_of(&processes);
    assert_eq!(
        results_of_the_snapshots(&events),
        [(true, Some("implement"))]
    );
    let state = state_saved_at(&stage, task.task, entry);
    assert!(state.join("half").exists());
    assert!(!state.join("rest").exists());
}

#[tokio::test]
async fn result_of_a_stopped_snapshot_moves_nothing_and_a_repeated_one_decides() {
    let stage = stage_with(TWO_STEPS);
    let (mut client, task, processes) = task_with_a_hanging_snapshot(&stage).await;

    soon(client.stop_task(&task)).await.unwrap();
    let events_after_the_stop = stage.events_with(1, "check_finished");
    wait_for_the_end_of(&processes);
    let item = only_attention_item(&mut client).await;
    write(&marker_of(&stage), "");
    soon(client.answer_attention(&task, item.number, answer("retry")))
        .await
        .unwrap();
    let events = stage.events_with(1, "turn_started");

    assert_eq!(
        events_named(&events_after_the_stop, "check_cancelled").len(),
        1
    );
    assert_eq!(
        results_of_the_snapshots(&events_after_the_stop),
        [(false, None)]
    );
    assert!(
        item.question.contains("the human stopped the commands"),
        "{}",
        item.question
    );
    assert_eq!(
        results_of_the_snapshots(&events),
        [(false, None), (true, Some("implement"))]
    );
}

#[tokio::test]
async fn working_copy_is_not_restored_while_the_stack_is_being_saved() {
    let stage = stage_with(TWO_STEPS);
    stage.write_project_config(&stack_that_saves_by(&["true"]));
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    stage.write_project_config(&stack_whose_saving_hangs(&stage));
    accept_the_changed_files(&mut client).await;
    soon(client.signal_ready(&task)).await.unwrap();
    let processes = processes_of_the_hanging_command(&stage);

    let refusal = refusal_of(soon(client.restore_task(&task, RestorePoint::BeforeTurn(1))).await);

    assert!(refusal.contains("stop it or wait"), "{refusal}");
    assert!(processes.iter().all(|pid| process_is_alive(*pid)));
}

#[tokio::test]
async fn states_are_removed_with_the_end_of_the_task_after_its_teardown() {
    let stage = stage_with(STEP_WITH_A_GATE);
    let states_at_the_teardown = stage.root().join("states-at-the-teardown");
    stage.write_project_config(&format!(
        "{}teardown = [\"ls '{}' > '{}'\"]\n",
        stack_that_saves_by(&[SAVE_INTO_AN_EMPTY_FOLDER]),
        states_of_the_task(&stage, 1).display(),
        states_at_the_teardown.display()
    ));
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(2, "copy_script_finished");
    let statistics = soon(client.gate_statistics(None)).await.unwrap();

    let entry = entries_into_steps(&events)[0];
    assert_eq!(
        fs::read_to_string(&states_at_the_teardown).unwrap().trim(),
        format!("{PROJECT}-{}-{entry}", task.task)
    );
    assert!(!states_of_the_task(&stage, task.task).exists());
    let [tally] = &statistics[..] else {
        panic!("one agent passed one gate: {statistics:#?}");
    };
    assert_eq!((tally.visits, tally.attempts), (1, 1));
}

#[tokio::test]
async fn abandoning_a_task_during_a_snapshot_leaves_neither_processes_nor_states() {
    let stage = stage_with(TWO_STEPS);
    let (mut client, task, processes) = task_with_a_hanging_snapshot(&stage).await;

    soon(client.abandon_task(&task)).await.unwrap();
    let events = stage.events_with(2, "copy_script_finished");

    wait_for_the_end_of(&processes);
    assert!(!states_of_the_task(&stage, task.task).exists());
    let late_result = events_named(&events, "check_finished")[0];
    assert_eq!(late_result.occurrence.step, None);
    assert!(
        late_result.sequence_number
            < events_named(&events, "copy_script_finished")[1].sequence_number
    );
}

#[tokio::test]
async fn abandoning_a_task_while_its_folder_is_being_emptied_leaves_no_folder() {
    let stage = stage_with(TWO_STEPS);
    stage.write_project_config(&stack_that_saves_by(&["false"]));
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "stack_snapshot_failed");
    let item = only_attention_item(&mut client).await;
    let state = state_saved_at(&stage, task.task, entries_into_steps(&events)[0]);
    for file in 0..FILES_THAT_TAKE_LONG_TO_REMOVE {
        fs::write(state.join(file.to_string()), "").unwrap();
    }

    soon(client.answer_attention(&task, item.number, answer("retry")))
        .await
        .unwrap();
    soon(client.abandon_task(&task)).await.unwrap();
    let events = stage.events_with(2, "copy_script_finished");

    assert!(!states_of_the_task(&stage, task.task).exists());
    assert_eq!(output_of_the_teardown(&stage, &events), None);
}

#[tokio::test]
async fn states_that_cannot_be_removed_are_named_in_the_output_of_the_teardown() {
    let stage = stage_with(TWO_STEPS);
    let states = states_of_the_task(&stage, 1);
    stage.write_project_config(&format!(
        "{}teardown = [\"rm -r '{states}' && touch '{states}'\"]\n",
        stack_that_saves_by(&["true"]),
        states = states.display()
    ));
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.abandon_task(&task)).await.unwrap();
    let events = stage.events_with(2, "copy_script_finished");

    let output = output_of_the_teardown(&stage, &events).unwrap();
    let last_line = output.lines().last().unwrap();
    assert!(
        last_line.starts_with(&format!(
            "the saved states of the stack in {} could not be removed: ",
            states.display()
        )),
        "{output}"
    );
}

#[tokio::test]
async fn cleaning_cut_by_a_restart_is_done_again() {
    let mut stage = stage_with(TWO_STEPS);
    let teardown_may_pass = stage.root().join("teardown-may-pass");
    let teardown_has_begun = stage.root().join("teardown-has-begun");
    stage.write_project_config(&format!(
        "{}teardown = [\"touch '{}'; until [ -e '{}' ]; do sleep 0.02; done\"]\n",
        stack_that_saves_by(&["true"]),
        teardown_has_begun.display(),
        teardown_may_pass.display()
    ));
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.abandon_task(&task)).await.unwrap();
    wait_until("the teardown to begin", || teardown_has_begun.exists());
    drop(client);

    stage.kill_daemon();
    let states_after_the_kill = states_of_the_task(&stage, task.task).exists();
    write(&teardown_may_pass, "");
    stage.start_daemon_again();
    stage.events_with(2, "copy_script_finished");

    assert!(states_after_the_kill);
    assert!(!states_of_the_task(&stage, task.task).exists());
}

#[tokio::test]
async fn reopened_task_takes_no_state_from_the_earlier_one() {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "remarks-worked-off");
    stage.write_workflow("feature", ONE_STEP);
    let seen_states = stage.root().join("seen-states");
    let list_the_states = format!(
        "ls \"$ARTEL_STACK_STATE/..\" >> '{}'",
        seen_states.display()
    );
    stage.write_project_config(&stack_that_saves_by(&[&list_the_states]));
    let mut client = client_with_the_project(&stage).await;
    let earlier = created_task(&mut client, "feature").await;
    stage.events_with(2, "copy_script_finished");
    soon(client.add_remark(ReviewRemark {
        project: earlier.project.clone(),
        task: earlier.task,
        text: "Name the cursor".to_owned(),
        file: None,
        line: None,
    }))
    .await
    .unwrap();
    let states_of_the_earlier_are_gone = !states_of_the_task(&stage, earlier.task).exists();

    let reopened = soon(client.reopen_task(&earlier, None, false))
        .await
        .unwrap();
    let events = stage.events_with(4, "copy_script_finished");

    assert!(states_of_the_earlier_are_gone);
    let [entry_of_the_earlier, entry_of_the_reopened] = entries_into_steps(&events)[..] else {
        panic!("every task entered one step");
    };
    assert_eq!(
        fs::read_to_string(&seen_states).unwrap(),
        format!(
            "{PROJECT}-{}-{entry_of_the_earlier}\n{PROJECT}-{}-{entry_of_the_reopened}\n",
            earlier.task, reopened.task
        )
    );
}
