#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::fs;

use artel_proto::{CheckKind, EventKind};
use daemon_stage::{git, write};
use task_console::{
    accept_the_changed_files, answer, artel, arteld, lines_of_the_branch_with_commits,
    number_of_the_last_attention, printed_by,
};
use task_stage::{SCRIPTED_AGENT, TaskStage, events_named, wait_until};

const PLAN_THEN_IMPLEMENT: &str = r#"
[[step]]
id = "plan"
instruction = "Write the plan into PLAN.md."
approve = true

[[step]]
id = "implement"
instruction = "Implement the plan."
gate = ["test -f PLAN.md", "test -f feature.txt"]
base_gate = false
"#;

const IMPLEMENT_THEN_DESCRIBE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."

[[step]]
id = "describe"
instruction = "Describe what you did."
approve = true
on_fail = "implement"
"#;

const STEP_WITHOUT_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Edit the file next to the copy."
"#;

const STEP_WITHOUT_A_GATE_FOR_THE_FEATURE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const STEP_WITH_A_RED_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Write the notes."
gate = ["test -f done.txt"]
base_gate = false
"#;

const DIALOG_WITH_A_QUICK_CHECK: &str = r#"
[[step]]
id = "implement"
instruction = "Write the notes."
mode = "dialog"
quick = ["echo notes.txt is missing; exit 4"]
"#;

const WAIT_FOR_THE_ANSWER_ABOUT_THE_FILES: &str = "waits\tno new work starts until you answer about the changed files with settings: \
     look at them with `artel attention list`";

const NO_READY_SIGNAL_QUESTION: &str = "The turn ended without a ready signal: \
                                        signal that the step is ready or tell the agent how to go on.";

fn stage_with_a_task(scenario: &str, steps: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(arteld(), scenario);
    create_a_task_on(&stage, steps);
    stage
}

fn create_a_task_on(stage: &TaskStage, steps: &str) {
    stage.write_workflow("feature", steps);
    printed_by(
        stage,
        &["project", "add", "web", "web-repository", "--no-check"],
    );
    let created = printed_by(
        stage,
        &["task", "create", "web", "feature", "Add the cursor"],
    );
    assert_eq!(
        created,
        format!("web/1\ton step {}\tAdd the cursor\n", first_step_of(steps))
    );
}

fn first_step_of(steps: &str) -> &str {
    steps
        .lines()
        .find_map(|line| line.strip_prefix("id = \""))
        .and_then(|rest_of_the_line| rest_of_the_line.strip_suffix('"'))
        .unwrap()
}

#[test]
fn task_of_two_steps_is_led_to_done_with_the_commands_of_artel() {
    let stage = stage_with_a_task("green-gate", PLAN_THEN_IMPLEMENT);

    let events = stage.events_with_attention(1, "no_ready_signal");
    let turn_without_a_signal = number_of_the_last_attention(&events, "no_ready_signal");
    let waiting_for_the_signal = printed_by(&stage, &["attention", "list"]);
    let signalled = printed_by(&stage, &["task", "signal-ready", "web/1"]);
    let events = stage.events_with_attention(1, "approval");
    let approval = number_of_the_last_attention(&events, "approval");
    let waiting_for_the_approval = printed_by(&stage, &["attention", "list"]);
    let approved = printed_by(&stage, &["review", "approve", "web/1"]);
    stage.events_with_attention(2, "no_ready_signal");
    let signalled_again = printed_by(&stage, &["task", "signal-ready", "web/1"]);
    stage.events_with(2, "copy_script_finished");
    let shown = printed_by(&stage, &["task", "show", "web/1"]);
    let listed = printed_by(&stage, &["task", "list"]);
    let listed_for_the_project = printed_by(&stage, &["task", "list", "--project", "web"]);

    assert_eq!(
        waiting_for_the_signal,
        format!(
            "web/1\titem {turn_without_a_signal}\tno_ready_signal\tstep plan\t{NO_READY_SIGNAL_QUESTION}\n"
        )
    );
    assert_eq!(signalled, "web/1\ton step plan\tAdd the cursor\n");
    assert_eq!(
        waiting_for_the_approval,
        format!(
            "web/1\titem {approval}\tapproval\tstep plan\tApprove step `plan`?\n\
             \trationale\tThe step has no gate: it got here by the ready signal.\n\
             \toption approve\tApprove the step\n\
             \toption reject\tReject it and return to step `plan`\n"
        )
    );
    assert_eq!(approved, "web/1\ton step implement\tAdd the cursor\n");
    assert_eq!(
        signalled_again,
        "web/1\ton step implement\tAdd the cursor\n"
    );
    assert_eq!(
        shown,
        format!(
            "web/1\tAdd the cursor\n\
             workflow\tfeature\n\
             state\tdone\n\
             turns\t2\n\
             copy\t{}\tbranch task/1-add-the-cursor\tbase {}\n\
             {}\
             step\tplan\tpassed\tauto\trole implement\tno gate\n\
             step\timplement\tpassed\tauto\trole implement\t\
             gate passed on attempt 1: test -f PLAN.md; test -f feature.txt\n",
            stage.copy_directory().display(),
            git(&stage.repository(), &["rev-parse", "main"]),
            lines_of_the_branch_with_commits(&stage, &["Add the cursor"])
        )
    );
    assert_eq!(listed, "web/1\tdone\tAdd the cursor\n");
    assert_eq!(listed_for_the_project, listed);
    assert_eq!(printed_by(&stage, &["attention", "list"]), "");
}

#[test]
fn rejection_with_remarks_returns_the_task_and_the_agent_gets_them_in_one_turn() {
    let stage = stage_with_a_task("rework", IMPLEMENT_THEN_DESCRIBE);
    stage.events_with_attention(1, "no_ready_signal");
    printed_by(&stage, &["task", "signal-ready", "web/1"]);
    stage.events_with_attention(2, "no_ready_signal");
    printed_by(&stage, &["task", "signal-ready", "web/1"]);
    stage.events_with_attention(1, "approval");

    let remarked = printed_by(
        &stage,
        &[
            "review",
            "remark",
            "web/1",
            "Name the cursor",
            "--file",
            "feature.txt",
            "--line",
            "1",
        ],
    );
    printed_by(
        &stage,
        &[
            "review",
            "remark",
            "web/1",
            "Mention the cursor",
            "--file",
            "README.md",
        ],
    );
    printed_by(&stage, &["review", "remark", "web/1", "Keep it short"]);
    let rejected = printed_by(&stage, &["review", "reject", "web/1"]);
    stage.events_with_attention(3, "no_ready_signal");

    assert_eq!(remarked, "web/1\ton step describe\tAdd the cursor\n");
    assert_eq!(rejected, "web/1\ton step implement\tAdd the cursor\n");
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 3),
        "The human rejected step `describe`, the task is back on step `implement`.\n\n\
         Remarks:\n\
         1. feature.txt:1: Name the cursor\n\
         2. README.md: Mention the cursor\n\
         3. Keep it short\n\n\
         Task: Add the cursor\n\n\
         Implement the feature."
    );
    let line_without_a_file = artel(
        &stage,
        &["review", "remark", "web/1", "Where?", "--line", "3"],
    );
    assert_eq!(line_without_a_file.exit_code, Some(2));
    assert!(
        line_without_a_file.errors.contains("--file"),
        "{}",
        line_without_a_file.errors
    );
}

#[test]
fn permission_request_is_listed_with_its_options_and_answered_by_one_of_them() {
    let stage = stage_with_a_task("permission-outside", STEP_WITHOUT_A_GATE);
    let events = stage.events_with_attention(1, "permission");
    let request = number_of_the_last_attention(&events, "permission");

    let listed = printed_by(&stage, &["attention", "list"]);
    let without_an_answer = artel(
        &stage,
        &["attention", "answer", "web/1", &request.to_string()],
    );
    let with_a_foreign_option = artel(
        &stage,
        &[
            "attention",
            "answer",
            "web/1",
            &request.to_string(),
            "--option",
            "always",
        ],
    );
    let answered = printed_by(
        &stage,
        &[
            "attention",
            "answer",
            "web/1",
            &request.to_string(),
            "--option",
            "allow",
        ],
    );
    let events = stage.events_with(1, "turn_ended");

    assert_eq!(
        listed,
        format!(
            "web/1\titem {request}\tpermission\tstep implement\t\
             Edit outside.txt next to the copy: {}\n\
             \toption allow\tAllow once\n\
             \toption reject\tReject\n",
            stage.copy_directory().join("../outside.txt").display()
        )
    );
    assert_eq!(without_an_answer.exit_code, Some(2));
    assert!(
        without_an_answer.errors.contains("--option"),
        "{}",
        without_an_answer.errors
    );
    assert_eq!(
        (
            with_a_foreign_option.exit_code,
            with_a_foreign_option.output.as_str(),
            with_a_foreign_option.errors.as_str()
        ),
        (
            Some(1),
            "",
            format!("artel: arteld refused: item {request} of task 1 has no option `always`\n")
                .as_str()
        )
    );
    assert_eq!(answered, "web/1\ton step implement\tAdd the cursor\n");
    let said_by_the_agent: String = events_named(&events, "agent_message")
        .into_iter()
        .map(|agent_message| stage.body_text(agent_message))
        .collect();
    assert_eq!(
        said_by_the_agent,
        "permission edit-outside: allowAfter the permission"
    );
}

#[test]
fn restore_prints_where_the_files_of_before_it_are_kept_and_that_point_gives_them_back() {
    let stage = stage_with_a_task("committed-work", STEP_WITH_A_RED_GATE);
    stage.events_with_attention(1, "no_ready_signal");
    printed_by(&stage, &["task", "signal-ready", "web/1"]);
    stage.events_with_attention(2, "no_ready_signal");
    let copy = stage.copy_directory();

    let restored = printed_by(&stage, &["task", "restore", "web/1", "--before-turn", "2"]);

    let events = stage.events_with(3, "checkpoint_saved");
    let saving_event = events_named(&events, "checkpoint_saved")
        .last()
        .unwrap()
        .sequence_number;
    assert_eq!(
        restored,
        format!(
            "restored refs/checkpoints/1/2\tthe files as they were before the restore \
             are kept at refs/checkpoints/1/before-restore-{saving_event}\n\
             the stack was left as it is: the project named no `snapshot` and `restore` commands \
             when the task was created\n"
        )
    );
    assert_eq!(
        fs::read_to_string(copy.join("notes.txt")).unwrap(),
        "first\n"
    );
    assert!(!copy.join("extra.txt").exists());

    let given_back = printed_by(
        &stage,
        &[
            "task",
            "restore",
            "web/1",
            "--before-restore",
            &saving_event.to_string(),
        ],
    );

    assert!(
        given_back.starts_with(&format!(
            "restored refs/checkpoints/1/before-restore-{saving_event}\t"
        )),
        "{given_back}"
    );
    assert_eq!(
        fs::read_to_string(copy.join("notes.txt")).unwrap(),
        "second\n"
    );
    assert_eq!(
        fs::read_to_string(copy.join("extra.txt")).unwrap(),
        "extra\n"
    );
    let without_a_point = artel(&stage, &["task", "restore", "web/1"]);
    assert_eq!(without_a_point.exit_code, Some(2));
    assert!(
        without_a_point.errors.contains("--before-turn"),
        "{}",
        without_a_point.errors
    );
    let with_both_points = artel(
        &stage,
        &[
            "task",
            "restore",
            "web/1",
            "--before-turn",
            "1",
            "--before-restore",
            "1",
        ],
    );
    assert_eq!(with_both_points.exit_code, Some(2));
    let to_a_missing_point = artel(&stage, &["task", "restore", "web/1", "--before-turn", "9"]);
    assert_eq!(
        (
            to_a_missing_point.exit_code,
            to_a_missing_point.errors.as_str()
        ),
        (
            Some(1),
            "artel: arteld refused: checkpoint refs/checkpoints/1/9 does not exist\n"
        )
    );
}

struct StackStage {
    stage: TaskStage,
}

impl StackStage {
    fn new() -> Self {
        let stage = TaskStage::with_one_agent(arteld(), "committed-work");
        write(&stage.root().join("stack"), "tables\n");
        Self { stage }
    }

    fn write_the_config_of_the_stack(&self, snapshot: &str, restore: &str) {
        self.write_the_config_of_the_stack_with(snapshot, restore, "true");
    }

    fn write_the_config_of_the_stack_with(&self, snapshot: &str, restore: &str, setup: &str) {
        self.stage.write_project_config(&format!(
            "[worktree]\nsetup = [{setup:?}]\nsnapshot = [{snapshot:?}]\nrestore = [{restore:?}]\n"
        ));
    }

    fn save(&self) -> String {
        format!("cp '{}/stack' \"$ARTEL_STACK_STATE/dump\"", self.root())
    }

    fn bring_back(&self) -> String {
        format!("cp \"$ARTEL_STACK_STATE/dump\" '{}/stack'", self.root())
    }

    fn after_the_marker(&self, marker: &str, command: &str) -> String {
        format!(
            "until test -f '{}/{marker}'; do sleep 0.05; done; {command}",
            self.root()
        )
    }

    fn put_the_marker(&self, marker: &str) {
        write(&self.stage.root().join(marker), "");
    }

    fn root(&self) -> String {
        self.stage.root().display().to_string()
    }

    fn lead_the_task_to_the_end_of_its_second_turn(&self) {
        create_a_task_on(&self.stage, STEP_WITH_A_RED_GATE);
        self.stage.events_with_attention(1, "no_ready_signal");
        printed_by(&self.stage, &["task", "signal-ready", "web/1"]);
        self.stage.events_with_attention(2, "no_ready_signal");
    }

    fn wait_for_the_returns_of_the_stack(&self, count: usize) {
        self.stage
            .events_when("the stack to be returned", |events| {
                let returned = EventKind::CheckFinished {
                    check: CheckKind::StackRestore,
                    passed: true,
                };
                events
                    .iter()
                    .filter(|event| event.occurrence.kind == returned)
                    .count()
                    == count
            });
    }

    fn number_of_the_last_restore(&self) -> u64 {
        events_named(&self.stage.events_of_the_task(), "restore_requested")
            .last()
            .unwrap()
            .sequence_number
    }

    fn shown_stack(&self) -> Option<String> {
        printed_by(&self.stage, &["task", "show", "web/1"])
            .lines()
            .find_map(|line| line.strip_prefix("stack\t"))
            .map(str::to_owned)
    }
}

#[test]
fn restore_tells_where_the_stack_goes_and_the_shown_task_tells_when_it_is_there() {
    let work = StackStage::new();
    work.write_the_config_of_the_stack(
        &work.save(),
        &work.after_the_marker("stack-may-return", &work.bring_back()),
    );
    work.lead_the_task_to_the_end_of_its_second_turn();
    let shown_before_the_restore = work.shown_stack();

    let restored = printed_by(
        &work.stage,
        &["task", "restore", "web/1", "--before-turn", "2"],
    );
    let shown_during_the_restore = work.shown_stack();
    work.put_the_marker("stack-may-return");
    work.wait_for_the_returns_of_the_stack(1);
    let shown_after_the_restore = work.shown_stack();
    let first_restore = work.number_of_the_last_restore();
    let given_back = printed_by(
        &work.stage,
        &[
            "task",
            "restore",
            "web/1",
            "--before-restore",
            &first_restore.to_string(),
        ],
    );
    work.wait_for_the_returns_of_the_stack(2);
    let shown_after_the_second_restore = work.shown_stack();
    let second_restore = work.number_of_the_last_restore();
    printed_by(&work.stage, &["task", "abandon", "web/1"]);
    let shown_after_the_end = work.shown_stack();

    assert_eq!(
        restored,
        format!(
            "restoring refs/checkpoints/1/2\tthe files as they are now will be kept at \
             refs/checkpoints/1/before-restore-{first_restore}\n\
             the stack goes back to its state at the start of step implement\n\
             see how it goes with `artel task show web/1`\n"
        )
    );
    assert_eq!(
        given_back,
        format!(
            "restoring refs/checkpoints/1/before-restore-{first_restore}\t\
             the files as they are now will be kept at \
             refs/checkpoints/1/before-restore-{second_restore}\n\
             the stack goes back to its state before restore {first_restore}\n\
             see how it goes with `artel task show web/1`\n"
        )
    );
    assert_eq!(
        [
            shown_before_the_restore,
            shown_during_the_restore,
            shown_after_the_restore,
            shown_after_the_second_restore,
            shown_after_the_end,
        ]
        .map(Option::unwrap),
        [
            "saved at the start of step implement".to_owned(),
            "restoring".to_owned(),
            "saved at the start of step implement".to_owned(),
            format!("saved before restore {first_restore}"),
            "not saved".to_owned(),
        ]
    );
}

#[test]
fn stack_is_shown_as_saving_only_while_it_is_saved_and_a_failure_is_told_to_the_human() {
    let work = StackStage::new();
    let failing_snapshot = work.after_the_marker("snapshot-may-end", "echo no database; exit 3");
    work.write_the_config_of_the_stack_with(
        &failing_snapshot,
        "true",
        &work.after_the_marker("setup-may-end", "true"),
    );
    let gate = work.after_the_marker("gate-may-end", "true");
    create_a_task_on(
        &work.stage,
        &format!(
            "[[step]]\nid = \"implement\"\ninstruction = \"Write the notes.\"\ngate = [{gate:?}]\n"
        ),
    );

    printed_by(&work.stage, &["task", "pause", "web/1"]);
    work.put_the_marker("setup-may-end");
    work.stage.events_with(1, "copy_script_finished");
    let shown_on_the_pause = work.shown_stack();
    printed_by(&work.stage, &["task", "resume", "web/1"]);
    work.stage.events_with(1, "check_command_started");
    let shown_during_the_base_gate = work.shown_stack();
    work.put_the_marker("gate-may-end");
    work.stage.events_with(2, "check_command_started");
    let shown_during_the_snapshot = work.shown_stack();
    work.put_the_marker("snapshot-may-end");
    let events = work.stage.events_with_attention(1, "stack_snapshot_failed");
    let failure = number_of_the_last_attention(&events, "stack_snapshot_failed");
    let shown_after_the_failure = work.shown_stack();
    let waiting_for_the_human = printed_by(&work.stage, &["attention", "list"]);
    answer(&work.stage, failure, "continue");
    work.stage.events_with_attention(1, "no_ready_signal");
    let shown_without_a_saved_state = work.shown_stack();
    let restored = printed_by(
        &work.stage,
        &["task", "restore", "web/1", "--before-turn", "1"],
    );

    assert_eq!(
        [
            shown_on_the_pause,
            shown_during_the_base_gate,
            shown_during_the_snapshot,
            shown_after_the_failure,
            shown_without_a_saved_state,
        ]
        .map(Option::unwrap),
        ["not saved", "not saved", "saving", "not saved", "not saved"]
    );
    assert_eq!(
        waiting_for_the_human,
        format!(
            "web/1\titem {failure}\tstack_snapshot_failed\tstep implement\t\
             The state of the stack was not saved at the start of step `implement`: \
             `{failing_snapshot}` exited with code 3. \
             Save it again, run the step without it or abandon the task?\n\
             \trationale\tWithout it a restore to a turn of this step returns only the files.\n\
             \toption continue\tRun the step without a saved state\n\
             \toption retry\tSave the state again\n\
             \toption abandon\tAbandon the task\n\
             \toutput\tno database\n"
        )
    );
    assert!(
        restored
            .ends_with("\nthe stack was left as it is: no state of it was saved for this point\n"),
        "{restored}"
    );
}

#[test]
fn held_restore_and_a_stack_that_did_not_return_are_told_to_the_human() {
    let work = StackStage::new();
    work.write_the_config_of_the_stack(&work.save(), &work.bring_back());
    work.lead_the_task_to_the_end_of_its_second_turn();
    work.write_the_config_of_the_stack("echo no database; exit 3", "echo no tables; exit 5");
    accept_the_changed_files(&work.stage);

    printed_by(
        &work.stage,
        &["task", "restore", "web/1", "--before-turn", "2"],
    );
    let events = work.stage.events_with_attention(1, "restore_held");
    let turn_without_a_signal = number_of_the_last_attention(&events, "no_ready_signal");
    let held = number_of_the_last_attention(&events, "restore_held");
    let shown_while_held = work.shown_stack();
    let waiting_while_held = printed_by(&work.stage, &["attention", "list"]);
    answer(&work.stage, held, "continue");
    let events = work.stage.events_with_attention(1, "stack_restore_failed");
    let unreturned = number_of_the_last_attention(&events, "stack_restore_failed");
    let shown_while_unreturned = work.shown_stack();
    let waiting_while_unreturned = printed_by(&work.stage, &["attention", "list"]);
    answer(&work.stage, unreturned, "continue");
    let shown_after_the_answer = work.shown_stack();

    let item_of_the_turn = format!(
        "web/1\titem {turn_without_a_signal}\tno_ready_signal\tstep implement\t\
         {NO_READY_SIGNAL_QUESTION}\n"
    );
    assert_eq!(
        [
            shown_while_held,
            shown_while_unreturned,
            shown_after_the_answer
        ]
        .map(Option::unwrap),
        ["restoring", "restoring", "not saved"]
    );
    assert_eq!(
        waiting_while_held,
        format!(
            "{item_of_the_turn}\
             web/1\titem {held}\trestore_held\tstep implement\t\
             The restore to the point before turn 2 is held and nothing has changed yet. \
             The present stack was not saved: `echo no database; exit 3` exited with code 3. \
             If you go on without saving it, nothing will bring it back. \
             Save it again, go on without it or cancel the restore?\n\
             \toption retry\tSave the stack again and go on\n\
             \toption continue\tGo on without saving the stack\n\
             \toption cancel\tCancel the restore\n\
             \toutput\tno database\n"
        )
    );
    assert_eq!(
        waiting_while_unreturned,
        format!(
            "{item_of_the_turn}\
             web/1\titem {unreturned}\tstack_restore_failed\tstep implement\t\
             The files are back at the point before turn 2, but the stack is not: \
             `echo no tables; exit 5` exited with code 5. \
             Return the stack again, leave it as it is or abandon the task?\n\
             \trationale\tThe commands may have changed a part of the stack. \
             `artel task restore` to another point is possible too.\n\
             \toption retry\tReturn the stack again\n\
             \toption continue\tLeave the stack as it is\n\
             \toption abandon\tAbandon the task\n\
             \toutput\tno tables\n"
        )
    );
}

#[test]
fn task_that_waits_for_the_answer_about_the_files_says_so_until_the_answer() {
    let stage = stage_with_a_task("hold", STEP_WITHOUT_A_GATE);
    stage.events_with(1, "turn_started");
    let shows_the_wait = || {
        printed_by(&stage, &["task", "show", "web/1"])
            .lines()
            .any(|line| line == WAIT_FOR_THE_ANSWER_ABOUT_THE_FILES)
    };

    let before_the_change = shows_the_wait();
    stage.write_project_config("[gate]\ntimeout = \"5m\"\n");
    let before_the_answer = shows_the_wait();
    let refused = artel(&stage, &["task", "create", "web", "feature", "Another"]);
    accept_the_changed_files(&stage);
    let after_the_answer = shows_the_wait();

    assert_eq!(
        [before_the_change, before_the_answer, after_the_answer],
        [false, true, false]
    );
    assert_eq!(
        (refused.exit_code, refused.errors.as_str()),
        (
            Some(1),
            "artel: arteld refused: project `web` starts no new work until you answer about \
             the changed files with settings: look at them with `artel attention list`\n"
        )
    );
}

#[test]
fn running_turn_is_stopped_and_the_task_is_abandoned() {
    let stage = stage_with_a_task("hold", STEP_WITHOUT_A_GATE);
    stage.events_with(1, "turn_started");
    wait_until("the agent to take the turn", || {
        stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap() == 1
    });

    let stopped = printed_by(&stage, &["task", "stop", "web/1"]);
    stage.events_with(1, "turn_ended");
    let stopped_again = artel(&stage, &["task", "stop", "web/1"]);
    let abandoned = printed_by(&stage, &["task", "abandon", "web/1"]);
    stage.events_with(2, "copy_script_finished");
    let listed = printed_by(&stage, &["task", "list"]);
    let shown = printed_by(&stage, &["task", "show", "web/1"]);

    assert_eq!(stopped, "web/1\ton step implement\tAdd the cursor\n");
    assert_eq!(
        (stopped_again.exit_code, stopped_again.errors.as_str()),
        (
            Some(1),
            "artel: arteld refused: task 1 runs neither a turn nor a gate now\n"
        )
    );
    assert_eq!(abandoned, "web/1\tabandoned\tAdd the cursor\n");
    assert_eq!(listed, abandoned);
    assert!(
        shown
            .lines()
            .any(|line| line == "branch\ttask/1-add-the-cursor\tnot checked"),
        "{shown}"
    );
}

#[test]
fn uncommitted_work_is_named_to_the_human_and_by_the_task_that_was_abandoned_with_it() {
    let stage = stage_with_a_task("work-never-committed", STEP_WITHOUT_A_GATE_FOR_THE_FEATURE);
    let events = stage.events_with_attention(1, "branch_not_ready");
    let unready_branch = number_of_the_last_attention(&events, "branch_not_ready");

    let waiting_for_the_human = printed_by(&stage, &["attention", "list"]);
    let abandoned = printed_by(
        &stage,
        &[
            "attention",
            "answer",
            "web/1",
            &unready_branch.to_string(),
            "--option",
            "abandon",
        ],
    );
    stage.events_with(2, "copy_script_finished");
    let shown = printed_by(&stage, &["task", "show", "web/1"]);

    assert_eq!(
        waiting_for_the_human,
        format!(
            "web/1\titem {unready_branch}\tbranch_not_ready\tstep implement\t\
             Files not committed: feature.txt. Accept this and go on with step `implement`?\n\
             \trationale\tThe agent was sent back 2 times in a row and it did not help.\n\
             \toption accept\tAccept this, the step goes on\n\
             \toption reject\tReject this, the agent has to put it right\n\
             \toption abandon\tAbandon the task\n"
        )
    );
    assert_eq!(abandoned, "web/1\tabandoned\tAdd the cursor\n");
    assert!(
        shown.contains(
            "\nbranch\ttask/1-add-the-cursor\tcommits 0\n\
             uncommitted\tfeature.txt\n"
        ),
        "{shown}"
    );
}

#[test]
fn branch_that_could_not_catch_up_is_shown_with_the_output_of_git_and_its_accepted_lag() {
    let stage = TaskStage::with_one_agent(arteld(), "conflict-never-resolved");
    let commit_to_main = stage.shell_command_committing_into_repository("feature.txt", "feed");
    stage.write_project_config(&format!("[worktree]\nsetup = [{commit_to_main:?}]\n"));
    create_a_task_on(&stage, STEP_WITHOUT_A_GATE_FOR_THE_FEATURE);
    let events = stage.events_with_attention(1, "branch_not_ready");
    let failed_sync = number_of_the_last_attention(&events, "branch_not_ready");

    let waiting_for_the_human = printed_by(&stage, &["attention", "list"]);
    printed_by(
        &stage,
        &[
            "attention",
            "answer",
            "web/1",
            &failed_sync.to_string(),
            "--option",
            "accept",
        ],
    );
    stage.events_with(1, "task_closed");
    let shown = printed_by(&stage, &["task", "show", "web/1"]);

    let main_commit = git(&stage.repository(), &["rev-parse", "main"]);
    assert!(
        waiting_for_the_human.contains(&format!(
            "Branch `task/1-add-the-cursor` is behind the main branch and could not be brought \
             up to date: `git rebase {main_commit}` stopped on a conflict. \
             Files in conflict: feature.txt. Accept this and go on with step `implement`?\n"
        )),
        "{waiting_for_the_human}"
    );
    assert!(
        waiting_for_the_human.contains("\toutput\tCONFLICT (add/add)"),
        "{waiting_for_the_human}"
    );
    assert!(
        shown.contains(
            "\nbranch\ttask/1-add-the-cursor\tcommits 1\tbehind the main branch by 1\t\
             sync refused\ncommit\t"
        ),
        "{shown}"
    );
}

#[test]
fn lag_is_asked_about_and_the_refusal_is_shown_with_the_task() {
    let stage = TaskStage::with_one_agent(arteld(), "work-committed-at-once");
    let commit_to_main = stage.shell_command_committing_into_repository("main.txt", "from main");
    stage.write_project_config(&format!(
        "sync = \"ask\"\n[worktree]\nsetup = [{commit_to_main:?}]\n"
    ));
    create_a_task_on(&stage, STEP_WITHOUT_A_GATE_FOR_THE_FEATURE);
    let events = stage.events_with_attention(1, "branch_behind");
    let lag = number_of_the_last_attention(&events, "branch_behind");

    let waiting_for_the_human = printed_by(&stage, &["attention", "list"]);
    let shown_before_the_answer = printed_by(&stage, &["task", "show", "web/1"]);
    printed_by(
        &stage,
        &[
            "attention",
            "answer",
            "web/1",
            &lag.to_string(),
            "--option",
            "continue",
        ],
    );
    stage.events_with(1, "task_closed");
    let shown = printed_by(&stage, &["task", "show", "web/1"]);

    assert_eq!(
        waiting_for_the_human,
        format!(
            "web/1\titem {lag}\tbranch_behind\tstep implement\t\
             Branch `task/1-add-the-cursor` is 1 commit behind the main branch. \
             Bring it up to date before step `implement` goes on?\n\
             \trationale\tThe project says `sync = \"ask\"`, so the harness does not choose by \
             itself.\n\
             \toption rebase\tRebase the branch onto the main branch\n\
             \toption merge\tMerge the main branch into it\n\
             \toption continue\tGo on without it until the main branch moves again\n\
             \toption abandon\tAbandon the task\n"
        )
    );
    assert!(
        shown_before_the_answer.contains("\tbehind the main branch by 1\ncommit\t"),
        "{shown_before_the_answer}"
    );
    assert!(
        shown.contains("\tbehind the main branch by 1\tsync refused\ncommit\t"),
        "{shown}"
    );
}

#[test]
fn task_is_created_on_an_existing_branch_and_a_wrong_name_is_refused_with_the_reason() {
    let stage = TaskStage::with_one_agent(arteld(), "work-committed-at-once");
    git(&stage.repository(), &["branch", "--quiet", "feature/login"]);
    stage.write_workflow("feature", STEP_WITHOUT_A_GATE_FOR_THE_FEATURE);
    printed_by(
        &stage,
        &["project", "add", "web", "web-repository", "--no-check"],
    );
    let create_on = |branch: &str| {
        artel(
            &stage,
            &[
                "task",
                "create",
                "web",
                "feature",
                "Add the cursor",
                "--branch",
                branch,
            ],
        )
    };

    let refused = create_on("no-such-branch");
    let created = create_on("feature/login");
    stage.events_with(1, "task_closed");
    let shown = printed_by(&stage, &["task", "show", "web/1"]);

    assert_eq!(
        (refused.exit_code, refused.errors.as_str()),
        (
            Some(1),
            "artel: arteld refused: there is no local branch no-such-branch in the repository\n"
        )
    );
    assert_eq!(
        (created.exit_code, created.output.as_str()),
        (Some(0), "web/1\ton step implement\tAdd the cursor\n")
    );
    assert!(
        shown.contains("\nbranch\tfeature/login\tcommits 1\n"),
        "{shown}"
    );
}

#[test]
fn commits_made_before_the_task_are_counted_and_named_apart_from_the_new_ones() {
    let stage = TaskStage::with_one_agent(arteld(), "work-committed-at-once");
    let repository = stage.repository();
    git(
        &repository,
        &["switch", "--quiet", "--create", "feature/login"],
    );
    stage.commit_into_repository("login.txt", "login form");
    stage.commit_into_repository("logout.txt", "logout button");
    git(&repository, &["switch", "--quiet", "main"]);
    let author = git(&repository, &["log", "-1", "--format=%an", "feature/login"]);
    stage.write_workflow("feature", STEP_WITHOUT_A_GATE_FOR_THE_FEATURE);
    printed_by(
        &stage,
        &["project", "add", "web", "web-repository", "--no-check"],
    );

    printed_by(
        &stage,
        &[
            "task",
            "create",
            "web",
            "feature",
            "Add the cursor",
            "--branch",
            "feature/login",
        ],
    );
    stage.events_with(1, "task_closed");
    let shown = printed_by(&stage, &["task", "show", "web/1"]);

    let commits = git(
        &repository,
        &["rev-list", "--reverse", "main..feature/login"],
    );
    let [login, logout, cursor] = commits.lines().collect::<Vec<_>>()[..] else {
        panic!("three commits are on the branch: {commits}");
    };
    assert!(
        shown.contains(&format!(
            "\nbranch\tfeature/login\tcommits 3\t2 made before the task\n\
             commit\t{login}\t{author}\tAdd login.txt\tmade before the task\n\
             commit\t{logout}\t{author}\tAdd logout.txt\tmade before the task\n\
             commit\t{cursor}\tAgent\tAdd the cursor\n"
        )),
        "{shown}"
    );
}

#[test]
fn closed_task_with_remarks_is_reopened_and_both_tasks_show_the_link() {
    let stage = TaskStage::with_one_agent(arteld(), "remarks-worked-off");
    create_a_task_on(&stage, STEP_WITHOUT_A_GATE_FOR_THE_FEATURE);
    stage.write_workflow(
        "fix",
        &STEP_WITHOUT_A_GATE_FOR_THE_FEATURE.replace("implement", "fix"),
    );
    stage.events_with(2, "copy_script_finished");

    let without_remarks = artel(&stage, &["task", "reopen", "web/1"]);
    let remarked = printed_by(
        &stage,
        &[
            "review",
            "remark",
            "web/1",
            "Name the cursor\nand keep it short",
            "--file",
            "feature.txt",
            "--line",
            "1",
        ],
    );
    printed_by(&stage, &["review", "remark", "web/1", "Mention it"]);
    let shown_with_remarks = printed_by(&stage, &["task", "show", "web/1"]);
    let reopened = printed_by(&stage, &["task", "reopen", "web/1", "--workflow", "fix"]);
    stage.events_with(4, "copy_script_finished");
    let shown_first = printed_by(&stage, &["task", "show", "web/1"]);
    let shown_second = printed_by(&stage, &["task", "show", "web/2"]);
    let listed = printed_by(&stage, &["task", "list"]);
    let reopened_again = artel(&stage, &["task", "reopen", "web/1"]);

    assert_eq!(
        (without_remarks.exit_code, without_remarks.errors.as_str()),
        (
            Some(1),
            "artel: arteld refused: task web/1 has no remarks: \
             say what the next task is to work on with \
             `artel review remark web/1 TEXT`, then reopen it\n"
        )
    );
    assert_eq!(remarked, "web/1\tdone\tAdd the cursor\n");
    assert!(
        shown_with_remarks.ends_with(
            "\nstep\timplement\tpassed\tauto\trole implement\tno gate\n\
             remark\tfeature.txt:1\tName the cursor\n\
             \ttext\tand keep it short\n\
             remark\tno file\tMention it\n"
        ),
        "{shown_with_remarks}"
    );
    assert_eq!(
        reopened,
        "web/2\ton step fix\tAdd the cursor\tcontinues web/1\n"
    );
    assert!(
        shown_first.starts_with(
            "web/1\tAdd the cursor\n\
             workflow\tfeature\n\
             state\tdone\n\
             continued by\tweb/2\n\
             turns\t1\n\
             branch\ttask/1-add-the-cursor\t"
        ),
        "{shown_first}"
    );
    assert!(!shown_first.contains("\nremark\t"), "{shown_first}");
    assert!(
        shown_second.starts_with(
            "web/2\tAdd the cursor\n\
             workflow\tfix\n\
             state\tdone\n\
             continues\tweb/1\n\
             turns\t1\n\
             copy\t"
        ),
        "{shown_second}"
    );
    assert_eq!(
        listed,
        "web/1\tdone\tAdd the cursor\n\
         web/2\tdone\tAdd the cursor\tcontinues web/1\n"
    );
    assert_eq!(
        (reopened_again.exit_code, reopened_again.errors.as_str()),
        (
            Some(1),
            "artel: arteld refused: task web/1 is continued by task web/2: go on with that one\n"
        )
    );
}

#[test]
fn shown_task_tells_where_the_uncommitted_changes_of_the_earlier_one_went() {
    for (keys, what_became_of_them) in [
        (&[][..], "carried over from"),
        (&["--discard-changes"][..], "left in"),
    ] {
        let stage = TaskStage::with_one_agent(arteld(), "remarks-worked-off");
        create_a_task_on(&stage, STEP_WITHOUT_A_GATE_FOR_THE_FEATURE);
        stage.events_with(2, "copy_script_finished");
        write(&stage.copy_directory().join("draft.txt"), "draft\n");
        printed_by(&stage, &["review", "remark", "web/1", "Name the cursor"]);

        printed_by(&stage, &[&["task", "reopen", "web/1"], keys].concat());
        let shown = printed_by(&stage, &["task", "show", "web/2"]);

        assert!(
            shown.contains(&format!(
                "\ncontinues\tweb/1\n\
                 uncommitted changes\t{what_became_of_them} refs/checkpoints/1/before-reopening-"
            )),
            "{shown}"
        );
    }
}

#[test]
fn address_that_names_no_task_is_refused_before_or_by_the_daemon() {
    let stage = stage_with_a_task("green-gate", PLAN_THEN_IMPLEMENT);

    let missing_task = artel(&stage, &["task", "show", "web/7"]);
    let not_an_address = artel(&stage, &["task", "show", "web"]);
    let missing_project = artel(&stage, &["task", "list", "--project", "ghost"]);

    assert_eq!(
        (missing_task.exit_code, missing_task.errors.as_str()),
        (Some(1), "artel: arteld refused: there is no task web/7\n")
    );
    assert_eq!(not_an_address.exit_code, Some(2));
    assert!(
        not_an_address
            .errors
            .contains("`web` is not a task address: expected <project>/<number>"),
        "{}",
        not_an_address.errors
    );
    assert_eq!(
        (missing_project.exit_code, missing_project.errors.as_str()),
        (
            Some(1),
            "artel: arteld refused: project `ghost` is not registered\n"
        )
    );
}

#[test]
fn feed_shows_the_red_quick_check_of_a_dialog_as_soon_as_it_ends() {
    let stage = stage_with_a_task("single_turn", DIALOG_WITH_A_QUICK_CHECK);
    printed_by(&stage, &["session", "send", "web/1", "Begin"]);
    let events = stage.events_with(1, "check_finished");

    let feed = printed_by(&stage, &["feed", "--project", "web"]);
    let waiting_for_the_human = printed_by(&stage, &["attention", "list"]);

    let line_of = |kind_name: &str| {
        let [event] = events_named(&events, kind_name)[..] else {
            panic!("`{kind_name}` was written once");
        };
        let start = format!(
            "web/{} {} {kind_name} ",
            event.sequence_number, event.occurrence.time
        );
        let line = feed.lines().find(|line| line.starts_with(&start));
        line.unwrap_or_else(|| panic!("no `{start}` in {feed}"))
    };
    let red_command = line_of("check_command_finished");
    for field in [
        "check=\"quick\"",
        "command=\"echo notes.txt is missing; exit 4\"",
        "exit_code=4",
        "step=\"implement\"",
        "turn=1",
        "body=",
    ] {
        assert!(red_command.contains(field), "no `{field}` in {red_command}");
    }
    let result = line_of("check_finished");
    assert!(result.contains("check=\"quick\""), "{result}");
    assert!(result.contains("passed=false"), "{result}");
    assert_eq!(waiting_for_the_human, "");
}
