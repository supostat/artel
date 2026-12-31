use artel_proto::{
    AnsweredAttention, AttentionAnswer, AttentionOption, AttentionReason, AttentionSubject,
    BranchLag, CheckedBranch, ChosenAnswer, ConditionState, GateState, ListedAttention, ListedTask,
    Operation, ReasonToLeaveTheStack, RemovedCopy, Request, Restoration, RestorePoint,
    ReviewRemark, SavedWork, ShownBranch, ShownCondition, ShownCopy, ShownGate, ShownRefusal,
    ShownStack, ShownStep, ShownTask, StackFate, StackMoment, StepMode, StepProgress, TaskAddress,
    TaskChangeSteps, TaskCreate, TaskList, TaskOutcome, TaskReopen, TaskRestore, TaskReturnToStep,
    UncommittedWork, WrittenRemark,
};
use jiff::Timestamp;
use serde_json::{Value, json};

const INVALID_PARAMS: i64 = -32602;

fn task_one_of_demo() -> TaskAddress {
    TaskAddress {
        project: "demo".to_owned(),
        task: 1,
    }
}

fn journal_of_demo() -> AttentionSubject {
    AttentionSubject::Journal {
        project: "demo".to_owned(),
    }
}

fn request_line(method: &str, params: &Value) -> String {
    json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params}).to_string()
}

#[test]
fn every_task_operation_is_one_json_rpc_line_and_reads_back() {
    let address = json!({"project": "demo", "task": 1});
    let operations_and_frames = [
        (
            Operation::TaskCreate(TaskCreate {
                project: "demo".to_owned(),
                workflow: "feature".to_owned(),
                title: "Add the cursor".to_owned(),
                branch: None,
            }),
            "task.create",
            json!({"project": "demo", "workflow": "feature", "title": "Add the cursor"}),
        ),
        (
            Operation::TaskCreate(TaskCreate {
                project: "demo".to_owned(),
                workflow: "feature".to_owned(),
                title: "Finish the login".to_owned(),
                branch: Some("feature/login".to_owned()),
            }),
            "task.create",
            json!({
                "project": "demo",
                "workflow": "feature",
                "title": "Finish the login",
                "branch": "feature/login",
            }),
        ),
        (
            Operation::TaskReopen(TaskReopen {
                project: "demo".to_owned(),
                task: 1,
                workflow: None,
                discard_changes: false,
            }),
            "task.reopen",
            address.clone(),
        ),
        (
            Operation::TaskReopen(TaskReopen {
                project: "demo".to_owned(),
                task: 1,
                workflow: Some("fix".to_owned()),
                discard_changes: true,
            }),
            "task.reopen",
            json!({"project": "demo", "task": 1, "workflow": "fix", "discard_changes": true}),
        ),
        (
            Operation::TaskList(TaskList {
                only_project: Some("demo".to_owned()),
            }),
            "task.list",
            json!({"only_project": "demo"}),
        ),
        (
            Operation::TaskShow(task_one_of_demo()),
            "task.show",
            address.clone(),
        ),
        (
            Operation::TaskStop(task_one_of_demo()),
            "task.stop",
            address.clone(),
        ),
        (
            Operation::TaskAbandon(task_one_of_demo()),
            "task.abandon",
            address.clone(),
        ),
        (
            Operation::TaskSignalReady(task_one_of_demo()),
            "task.signal_ready",
            address.clone(),
        ),
        (
            Operation::TaskSkipStep(task_one_of_demo()),
            "task.skip_step",
            address.clone(),
        ),
        (
            Operation::TaskPause(task_one_of_demo()),
            "task.pause",
            address.clone(),
        ),
        (
            Operation::TaskResume(task_one_of_demo()),
            "task.resume",
            address.clone(),
        ),
        (
            Operation::TaskSteps(task_one_of_demo()),
            "task.steps",
            address.clone(),
        ),
        (
            Operation::TaskChangeSteps(TaskChangeSteps {
                project: "demo".to_owned(),
                task: 1,
                file: "/plans/plan.toml".into(),
                plan: "revision = 1\n".to_owned(),
            }),
            "task.change_steps",
            json!({
                "project": "demo",
                "task": 1,
                "file": "/plans/plan.toml",
                "plan": "revision = 1\n",
            }),
        ),
        (
            Operation::TaskReturnToStep(TaskReturnToStep {
                project: "demo".to_owned(),
                task: 1,
                step: "plan".to_owned(),
                remark: None,
            }),
            "task.return_to_step",
            json!({"project": "demo", "task": 1, "step": "plan"}),
        ),
        (
            Operation::TaskReturnToStep(TaskReturnToStep {
                project: "demo".to_owned(),
                task: 1,
                step: "plan".to_owned(),
                remark: Some("Plan it per subscriber".to_owned()),
            }),
            "task.return_to_step",
            json!({
                "project": "demo",
                "task": 1,
                "step": "plan",
                "remark": "Plan it per subscriber",
            }),
        ),
        (
            Operation::TaskRestore(TaskRestore {
                project: "demo".to_owned(),
                task: 1,
                to: RestorePoint::BeforeTurn(2),
            }),
            "task.restore",
            json!({"project": "demo", "task": 1, "to": {"before_turn": 2}}),
        ),
        (
            Operation::TaskRestore(TaskRestore {
                project: "demo".to_owned(),
                task: 1,
                to: RestorePoint::BeforeRestore(41),
            }),
            "task.restore",
            json!({"project": "demo", "task": 1, "to": {"before_restore": 41}}),
        ),
        (
            Operation::AttentionAnswer(AttentionAnswer {
                subject: AttentionSubject::Task(task_one_of_demo()),
                attention: 17,
                answer: ChosenAnswer::Option("approve".to_owned()),
            }),
            "attention.answer",
            json!({"project": "demo", "task": 1, "attention": 17, "answer": {"option": "approve"}}),
        ),
        (
            Operation::AttentionAnswer(AttentionAnswer {
                subject: AttentionSubject::Task(task_one_of_demo()),
                attention: 17,
                answer: ChosenAnswer::Text("Use the cursor".to_owned()),
            }),
            "attention.answer",
            json!({
                "project": "demo",
                "task": 1,
                "attention": 17,
                "answer": {"text": "Use the cursor"},
            }),
        ),
        (
            Operation::AttentionAnswer(AttentionAnswer {
                subject: journal_of_demo(),
                attention: 43,
                answer: ChosenAnswer::Option("seen".to_owned()),
            }),
            "attention.answer",
            json!({
                "project": "demo",
                "subject": "journal",
                "attention": 43,
                "answer": {"option": "seen"},
            }),
        ),
        (
            Operation::AttentionAnswer(AttentionAnswer {
                subject: AttentionSubject::Settings,
                attention: 9,
                answer: ChosenAnswer::Option("accept".to_owned()),
            }),
            "attention.answer",
            json!({"subject": "settings", "attention": 9, "answer": {"option": "accept"}}),
        ),
        (
            Operation::AttentionAnswer(AttentionAnswer {
                subject: AttentionSubject::Processes,
                attention: 11,
                answer: ChosenAnswer::Option("end".to_owned()),
            }),
            "attention.answer",
            json!({"subject": "processes", "attention": 11, "answer": {"option": "end"}}),
        ),
        (
            Operation::ReviewRemark(ReviewRemark {
                project: "demo".to_owned(),
                task: 1,
                text: "Name the cursor".to_owned(),
                file: Some("src/feed.rs".to_owned()),
                line: Some(12),
            }),
            "review.remark",
            json!({
                "project": "demo",
                "task": 1,
                "text": "Name the cursor",
                "file": "src/feed.rs",
                "line": 12,
            }),
        ),
        (
            Operation::ReviewRemark(ReviewRemark {
                project: "demo".to_owned(),
                task: 1,
                text: "Too long".to_owned(),
                file: None,
                line: None,
            }),
            "review.remark",
            json!({"project": "demo", "task": 1, "text": "Too long"}),
        ),
        (
            Operation::ReviewApprove(task_one_of_demo()),
            "review.approve",
            address.clone(),
        ),
        (
            Operation::ReviewReject(task_one_of_demo()),
            "review.reject",
            address,
        ),
    ];

    for (operation, method, params) in operations_and_frames {
        let request = Request { id: 7, operation };
        let line = request.to_line().unwrap();

        assert!(!line.contains('\n'), "a frame takes exactly one line");
        assert_eq!(
            serde_json::from_str::<Value>(&line).unwrap(),
            json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params})
        );
        assert_eq!(Request::from_line(&line).unwrap(), request);
    }
}

#[test]
fn the_attention_queue_is_asked_for_without_params() {
    let request = Request {
        id: 7,
        operation: Operation::AttentionList,
    };
    let line = request.to_line().unwrap();

    assert_eq!(
        serde_json::from_str::<Value>(&line).unwrap(),
        json!({"jsonrpc": "2.0", "id": 7, "method": "attention.list"})
    );
    assert_eq!(Request::from_line(&line).unwrap(), request);
}

#[test]
fn a_task_list_without_params_covers_every_project() {
    let request = Request::from_line(r#"{"jsonrpc":"2.0","id":1,"method":"task.list"}"#).unwrap();

    assert_eq!(request.operation, Operation::TaskList(TaskList::default()));
}

#[test]
fn params_with_an_unknown_field_or_two_restore_points_are_refused() {
    let refused_lines = [
        request_line(
            "task.show",
            &json!({"project": "demo", "task": 1, "verbose": true}),
        ),
        request_line(
            "task.reopen",
            &json!({"project": "demo", "task": 1, "branch": "feature/login"}),
        ),
        request_line(
            "task.skip_step",
            &json!({"project": "demo", "task": 1, "step": "implement"}),
        ),
        request_line(
            "task.return_to_step",
            &json!({"project": "demo", "task": 1}),
        ),
        request_line(
            "task.change_steps",
            &json!({"project": "demo", "task": 1, "plan": "revision = 1\n"}),
        ),
        request_line(
            "task.restore",
            &json!({"project": "demo", "task": 1, "to": {"before_turn": 2, "before_restore": 41}}),
        ),
        request_line(
            "attention.answer",
            &json!({"project": "demo", "task": 1, "attention": 17, "answer": {}}),
        ),
        request_line(
            "attention.answer",
            &json!({
                "project": "demo",
                "task": 1,
                "attention": 17,
                "answer": {"option": "approve"},
                "step": "implement",
            }),
        ),
    ];

    for line in refused_lines {
        let refusal = Request::from_line(&line).unwrap_err();

        assert_eq!(refusal.id, Some(7), "line: {line}");
        assert_eq!(
            refusal.outcome.unwrap_err().code,
            INVALID_PARAMS,
            "line: {line}"
        );
    }
}

#[test]
fn a_task_address_is_written_as_the_project_a_slash_and_the_number() {
    let address: TaskAddress = "demo/12".parse().unwrap();

    assert_eq!(
        address,
        TaskAddress {
            project: "demo".to_owned(),
            task: 12
        }
    );
    assert_eq!(address.to_string(), "demo/12");
    for not_an_address in ["demo", "demo/", "/12", "demo/twelve", "demo/-1"] {
        assert_eq!(
            not_an_address.parse::<TaskAddress>().unwrap_err(),
            format!("`{not_an_address}` is not a task address: expected <project>/<number>")
        );
    }
}

#[test]
fn an_answer_about_no_subject_or_about_two_is_refused() {
    let answer_about = |subject: &Value| {
        let mut params = subject.as_object().unwrap().clone();
        params.insert("attention".to_owned(), json!(17));
        params.insert("answer".to_owned(), json!({"option": "seen"}));
        request_line("attention.answer", &Value::Object(params))
    };

    for subject in [
        json!({}),
        json!({"project": "demo"}),
        json!({"task": 1}),
        json!({"subject": "journal"}),
        json!({"project": "demo", "task": 1, "subject": "journal"}),
        json!({"project": "demo", "subject": "settings"}),
        json!({"project": "demo", "subject": "processes"}),
        json!({"task": 1, "subject": "processes"}),
        json!({"project": "demo", "subject": "branch"}),
    ] {
        let refusal = Request::from_line(&answer_about(&subject)).unwrap_err();

        assert_eq!(
            refusal.outcome.unwrap_err().code,
            INVALID_PARAMS,
            "subject: {subject}"
        );
    }
}

#[test]
fn the_subject_of_an_item_is_written_as_an_address() {
    let subjects = [
        ("demo/1", AttentionSubject::Task(task_one_of_demo())),
        ("demo/journal", journal_of_demo()),
        ("settings", AttentionSubject::Settings),
        ("processes", AttentionSubject::Processes),
    ];

    for (address, subject) in subjects {
        assert_eq!(address.parse::<AttentionSubject>().unwrap(), subject);
        assert_eq!(subject.to_string(), address);
    }
    for not_an_address in [
        "demo",
        "/journal",
        "journal",
        "demo/settings",
        "demo/processes",
        "demo/twelve",
    ] {
        assert_eq!(
            not_an_address.parse::<AttentionSubject>().unwrap_err(),
            format!(
                "`{not_an_address}` is not an address of the attention queue: \
                 expected <project>/<number>, <project>/journal, settings or processes"
            )
        );
    }
}

#[test]
fn a_listed_task_names_its_step_or_its_outcome_its_pause_and_the_task_it_continues() {
    let running = ListedTask {
        project: "demo".to_owned(),
        task: 1,
        title: "Add the cursor".to_owned(),
        step: Some("plan".to_owned()),
        paused: false,
        skipped_after_the_pause: false,
        outcome: None,
        continues: None,
    };
    let paused = ListedTask {
        paused: true,
        ..running.clone()
    };
    let skipped_after_the_pause = ListedTask {
        skipped_after_the_pause: true,
        ..paused.clone()
    };
    let closed = ListedTask {
        step: None,
        outcome: Some(TaskOutcome::Abandoned),
        ..running.clone()
    };
    let continuing = ListedTask {
        task: 2,
        continues: Some(1),
        ..running.clone()
    };

    assert_eq!(
        serde_json::to_value(&running).unwrap(),
        json!({"project": "demo", "task": 1, "title": "Add the cursor", "step": "plan"})
    );
    let written_on_pause = serde_json::to_value(&paused).unwrap();
    assert_eq!(
        written_on_pause,
        json!({
            "project": "demo",
            "task": 1,
            "title": "Add the cursor",
            "step": "plan",
            "paused": true,
        })
    );
    assert_eq!(
        serde_json::from_value::<ListedTask>(written_on_pause).unwrap(),
        paused
    );
    let written_before_the_skip = serde_json::to_value(&skipped_after_the_pause).unwrap();
    assert_eq!(
        written_before_the_skip,
        json!({
            "project": "demo",
            "task": 1,
            "title": "Add the cursor",
            "step": "plan",
            "paused": true,
            "skipped_after_the_pause": true,
        })
    );
    assert_eq!(
        serde_json::from_value::<ListedTask>(written_before_the_skip).unwrap(),
        skipped_after_the_pause
    );
    assert_eq!(
        serde_json::to_value(&closed).unwrap(),
        json!({"project": "demo", "task": 1, "title": "Add the cursor", "outcome": "abandoned"})
    );
    let written = serde_json::to_value(&continuing).unwrap();
    assert_eq!(
        written,
        json!({
            "project": "demo",
            "task": 2,
            "title": "Add the cursor",
            "step": "plan",
            "continues": 1,
        })
    );
    assert_eq!(
        serde_json::from_value::<ListedTask>(written).unwrap(),
        continuing
    );
}

#[test]
fn an_answered_item_gives_its_task_the_rejected_files_or_nothing() {
    let task = ListedTask {
        project: "demo".to_owned(),
        task: 1,
        title: "Add the cursor".to_owned(),
        step: Some("plan".to_owned()),
        paused: false,
        skipped_after_the_pause: false,
        outcome: None,
        continues: None,
    };

    for (answered, written) in [
        (
            AnsweredAttention::AboutATask(task),
            json!({"project": "demo", "task": 1, "title": "Add the cursor", "step": "plan"}),
        ),
        (
            AnsweredAttention::WithRejectedFiles {
                rejected: "refs/artel/rejected/4096".to_owned(),
            },
            json!({"rejected": "refs/artel/rejected/4096"}),
        ),
        (AnsweredAttention::Recorded, Value::Null),
    ] {
        assert_eq!(serde_json::to_value(&answered).unwrap(), written);
        assert_eq!(
            serde_json::from_value::<AnsweredAttention>(written).unwrap(),
            answered
        );
    }
}

#[test]
fn a_shown_task_carries_its_copy_and_the_state_of_every_step_and_gate() {
    let shown = ShownTask {
        project: "demo".to_owned(),
        task: 1,
        title: "Add the cursor".to_owned(),
        workflow: "feature".to_owned(),
        paused: true,
        skipped_after_the_pause: true,
        outcome: None,
        continues: None,
        saved_work: None,
        continued_by: None,
        last_turn: 3,
        copy: Some(ShownCopy {
            directory: "/copies/demo-1".to_owned(),
            branch: "task/1-add-the-cursor".to_owned(),
            base: "0a1b2c".to_owned(),
            base_branch: Some("refs/heads/main".to_owned()),
        }),
        removed_copy: None,
        stack: None,
        branch: Some(ShownBranch {
            name: "task/1-add-the-cursor".to_owned(),
            last_check: Some(CheckedBranch {
                current_branch: Some("task/1-add-the-cursor".to_owned()),
                uncommitted: vec!["notes.txt".to_owned()],
                lag: Some(BranchLag {
                    main_commit: "9f8e7d".to_owned(),
                    commits_behind: 2,
                }),
                ..CheckedBranch::default()
            }),
            sync_refused: true,
        }),
        steps: vec![
            ShownStep {
                id: "plan".to_owned(),
                mode: StepMode::Dialog,
                role: "implement".to_owned(),
                progress: StepProgress::Passed,
                gate: None,
                condition: None,
            },
            ShownStep {
                id: "design".to_owned(),
                mode: StepMode::Auto,
                role: "implement".to_owned(),
                progress: StepProgress::Skipped,
                gate: None,
                condition: Some(ShownCondition {
                    commands: vec!["test -d design".to_owned()],
                    state: ConditionState::NotMet,
                }),
            },
            ShownStep {
                id: "implement".to_owned(),
                mode: StepMode::Auto,
                role: "implement".to_owned(),
                progress: StepProgress::Current,
                gate: Some(ShownGate {
                    commands: vec!["make check".to_owned()],
                    state: GateState::Failed,
                    attempt: Some(2),
                }),
                condition: None,
            },
            ShownStep {
                id: "review".to_owned(),
                mode: StepMode::Dialog,
                role: "review".to_owned(),
                progress: StepProgress::Waiting,
                gate: Some(ShownGate {
                    commands: vec!["make lint".to_owned()],
                    state: GateState::NotRun,
                    attempt: None,
                }),
                condition: Some(ShownCondition {
                    commands: vec!["test -d src".to_owned(), "test -f review.md".to_owned()],
                    state: ConditionState::NotChecked,
                }),
            },
        ],
        refusals: Vec::new(),
        remarks: Vec::new(),
        stalled: None,
        waits_for_an_answer_about_files: true,
        waits_for_an_answer_about_the_journal: true,
        waits_for_an_answer_about_processes: true,
    };

    let json = serde_json::to_value(&shown).unwrap();

    assert_eq!(
        json,
        json!({
            "project": "demo",
            "task": 1,
            "title": "Add the cursor",
            "workflow": "feature",
            "paused": true,
            "skipped_after_the_pause": true,
            "waits_for_an_answer_about_files": true,
            "waits_for_an_answer_about_the_journal": true,
            "waits_for_an_answer_about_processes": true,
            "last_turn": 3,
            "copy": {
                "directory": "/copies/demo-1",
                "branch": "task/1-add-the-cursor",
                "base": "0a1b2c",
                "base_branch": "refs/heads/main",
            },
            "branch": {
                "name": "task/1-add-the-cursor",
                "last_check": {
                    "current_branch": "task/1-add-the-cursor",
                    "uncommitted": ["notes.txt"],
                    "lag": {"main_commit": "9f8e7d", "commits_behind": 2},
                },
                "sync_refused": true,
            },
            "steps": [
                {"id": "plan", "mode": "dialog", "role": "implement", "progress": "passed"},
                {
                    "id": "design",
                    "mode": "auto",
                    "role": "implement",
                    "progress": "skipped",
                    "condition": {"commands": ["test -d design"], "state": "not_met"},
                },
                {
                    "id": "implement",
                    "mode": "auto",
                    "role": "implement",
                    "progress": "current",
                    "gate": {"commands": ["make check"], "state": "failed", "attempt": 2},
                },
                {
                    "id": "review",
                    "mode": "dialog",
                    "role": "review",
                    "progress": "waiting",
                    "gate": {"commands": ["make lint"], "state": "not_run"},
                    "condition": {
                        "commands": ["test -d src", "test -f review.md"],
                        "state": "not_checked",
                    },
                },
            ],
        })
    );
    assert_eq!(serde_json::from_value::<ShownTask>(json).unwrap(), shown);
}

#[test]
fn every_state_of_a_condition_has_its_name() {
    let states_and_names = [
        (ConditionState::NotChecked, "not_checked"),
        (ConditionState::Running, "running"),
        (ConditionState::Met, "met"),
        (ConditionState::NotMet, "not_met"),
        (ConditionState::Unknown, "unknown"),
    ];

    for (state, name) in states_and_names {
        assert_eq!(serde_json::to_value(state).unwrap(), json!(name));
        assert_eq!(
            serde_json::from_value::<ConditionState>(json!(name)).unwrap(),
            state
        );
    }
}

#[test]
fn a_shown_task_carries_its_neighbours_in_the_chain_and_the_remarks_not_handed_over_yet() {
    let shown = ShownTask {
        project: "demo".to_owned(),
        task: 2,
        title: "Add the cursor".to_owned(),
        workflow: "feature".to_owned(),
        paused: false,
        skipped_after_the_pause: false,
        outcome: Some(TaskOutcome::Done),
        continues: Some(1),
        saved_work: Some(SavedWork {
            checkpoint: "refs/checkpoints/1/before-reopening-40".to_owned(),
            uncommitted: UncommittedWork::LeftInTheCheckpoint,
        }),
        continued_by: Some(3),
        last_turn: 3,
        copy: None,
        removed_copy: None,
        stack: None,
        branch: None,
        steps: Vec::new(),
        refusals: Vec::new(),
        remarks: vec![
            WrittenRemark {
                text: "Name the cursor".to_owned(),
                file: Some("src/feed.rs".to_owned()),
                line: Some(12),
            },
            WrittenRemark {
                text: "Too long".to_owned(),
                file: None,
                line: None,
            },
        ],
        stalled: None,
        waits_for_an_answer_about_files: false,
        waits_for_an_answer_about_the_journal: false,
        waits_for_an_answer_about_processes: false,
    };

    let json = serde_json::to_value(&shown).unwrap();

    assert_eq!(
        json,
        json!({
            "project": "demo",
            "task": 2,
            "title": "Add the cursor",
            "workflow": "feature",
            "outcome": "done",
            "continues": 1,
            "saved_work": {
                "checkpoint": "refs/checkpoints/1/before-reopening-40",
                "uncommitted": "left_in_the_checkpoint",
            },
            "continued_by": 3,
            "last_turn": 3,
            "steps": [],
            "remarks": [
                {"text": "Name the cursor", "file": "src/feed.rs", "line": 12},
                {"text": "Too long"},
            ],
        })
    );
    assert_eq!(serde_json::from_value::<ShownTask>(json).unwrap(), shown);
}

fn frame_of_a_done_task() -> Value {
    json!({
        "project": "demo",
        "task": 1,
        "title": "Add the cursor",
        "workflow": "feature",
        "outcome": "done",
        "last_turn": 3,
        "steps": [],
    })
}

#[test]
fn a_shown_task_names_the_copy_removed_by_its_term_and_the_checkpoint_with_its_changes() {
    let removed_at: Timestamp = "2026-12-30T10:00:00Z".parse().unwrap();
    let removals_and_frames = [
        (
            RemovedCopy {
                removed_at,
                after_days: Some(7),
                checkpoint: Some("refs/checkpoints/1/before-removal".to_owned()),
            },
            json!({
                "removed_at": "2026-12-30T10:00:00Z",
                "after_days": 7,
                "checkpoint": "refs/checkpoints/1/before-removal",
            }),
        ),
        (
            RemovedCopy {
                removed_at,
                after_days: Some(7),
                checkpoint: None,
            },
            json!({"removed_at": "2026-12-30T10:00:00Z", "after_days": 7}),
        ),
        (
            RemovedCopy {
                removed_at,
                after_days: None,
                checkpoint: Some("refs/checkpoints/1/before-removal".to_owned()),
            },
            json!({
                "removed_at": "2026-12-30T10:00:00Z",
                "checkpoint": "refs/checkpoints/1/before-removal",
            }),
        ),
    ];

    for (removed_copy, frame_of_the_removal) in removals_and_frames {
        let mut frame = frame_of_a_done_task();
        frame["removed_copy"] = frame_of_the_removal;

        let shown: ShownTask = serde_json::from_value(frame.clone()).unwrap();

        assert_eq!(shown.removed_copy, Some(removed_copy));
        assert_eq!(serde_json::to_value(&shown).unwrap(), frame);
    }
}

#[test]
fn a_shown_task_of_an_earlier_daemon_says_nothing_about_a_removed_copy() {
    let shown: ShownTask = serde_json::from_value(frame_of_a_done_task()).unwrap();

    assert_eq!(shown.removed_copy, None);
}

#[test]
fn a_shown_task_tells_what_became_of_the_state_of_its_stack() {
    let states_and_frames = [
        (ShownStack::NotSaved, json!({"state": "not_saved"})),
        (ShownStack::Saving, json!({"state": "saving"})),
        (
            ShownStack::Saved {
                moment: StackMoment::StartOfStep("implement".to_owned()),
            },
            json!({"state": "saved", "moment": {"start_of_step": "implement"}}),
        ),
        (
            ShownStack::Saved {
                moment: StackMoment::BeforeRestore(41),
            },
            json!({"state": "saved", "moment": {"before_restore": 41}}),
        ),
        (ShownStack::Restoring, json!({"state": "restoring"})),
    ];

    for (stack, frame_of_the_stack) in states_and_frames {
        let mut frame = frame_of_a_done_task();
        frame["stack"] = frame_of_the_stack;

        let shown: ShownTask = serde_json::from_value(frame.clone()).unwrap();

        assert_eq!(shown.stack, Some(stack));
        assert_eq!(serde_json::to_value(&shown).unwrap(), frame);
    }
}

#[test]
fn a_shown_task_of_an_earlier_daemon_says_nothing_about_its_stack() {
    let shown: ShownTask = serde_json::from_value(frame_of_a_done_task()).unwrap();

    assert_eq!(shown.stack, None);
    assert_eq!(
        serde_json::to_value(&shown).unwrap(),
        frame_of_a_done_task()
    );
}

#[test]
fn a_shown_task_names_who_was_refused_which_operation_and_how_many_times() {
    let mut frame = frame_of_a_done_task();
    frame["refusals"] = json!([
        {
            "operation": "review.approve",
            "agent": "scripted",
            "times": 2,
            "last_at": "2026-12-28T10:00:00Z",
        },
        {"operation": "task.list", "times": 1, "last_at": "2026-12-28T10:05:00Z"},
    ]);

    let shown: ShownTask = serde_json::from_value(frame.clone()).unwrap();

    assert_eq!(
        shown.refusals,
        [
            ShownRefusal {
                operation: "review.approve".to_owned(),
                agent: Some("scripted".to_owned()),
                times: 2,
                last_at: "2026-12-28T10:00:00Z".parse().unwrap(),
            },
            ShownRefusal {
                operation: "task.list".to_owned(),
                agent: None,
                times: 1,
                last_at: "2026-12-28T10:05:00Z".parse().unwrap(),
            },
        ]
    );
    assert_eq!(serde_json::to_value(&shown).unwrap(), frame);
}

#[test]
fn a_shown_task_of_an_earlier_daemon_waits_for_no_answer_about_the_journal_or_processes() {
    let shown: ShownTask = serde_json::from_value(frame_of_a_done_task()).unwrap();

    assert!(!shown.waits_for_an_answer_about_the_journal);
    assert!(!shown.waits_for_an_answer_about_processes);
}

#[test]
fn a_shown_task_of_an_earlier_daemon_says_nothing_about_refusals() {
    let shown: ShownTask = serde_json::from_value(frame_of_a_done_task()).unwrap();

    assert_eq!(shown.refusals, []);
    assert_eq!(
        serde_json::to_value(&shown).unwrap(),
        frame_of_a_done_task()
    );
}

#[test]
fn a_branch_that_nobody_kept_from_a_sync_says_nothing_about_a_refusal() {
    let branch = ShownBranch {
        name: "task/1-add-the-cursor".to_owned(),
        last_check: None,
        sync_refused: false,
    };

    let json = serde_json::to_value(&branch).unwrap();

    assert_eq!(json, json!({"name": "task/1-add-the-cursor"}));
    assert_eq!(serde_json::from_value::<ShownBranch>(json).unwrap(), branch);
}

#[test]
fn a_listed_attention_item_carries_its_question_options_and_output() {
    let item = ListedAttention {
        subject: AttentionSubject::Task(task_one_of_demo()),
        number: 17,
        step: None,
        reason: AttentionReason::CopySetupFailed,
        question: "`setup` of the working copy failed with exit code 4.".to_owned(),
        options: vec![AttentionOption {
            id: "retry".to_owned(),
            label: "Prepare the working copy again".to_owned(),
        }],
        recommended: None,
        rationale: None,
        output: Some("$ npm ci\nno network\n".to_owned()),
    };

    let json = serde_json::to_value(&item).unwrap();

    assert_eq!(
        json,
        json!({
            "project": "demo",
            "task": 1,
            "number": 17,
            "reason": "copy_setup_failed",
            "question": "`setup` of the working copy failed with exit code 4.",
            "options": [{"id": "retry", "label": "Prepare the working copy again"}],
            "output": "$ npm ci\nno network\n",
        })
    );
    assert_eq!(
        serde_json::from_value::<ListedAttention>(json).unwrap(),
        item
    );
}

#[test]
fn a_listed_item_without_a_task_names_the_journal_the_settings_or_the_processes() {
    let subjects_and_their_fields = [
        (
            journal_of_demo(),
            json!({"project": "demo", "subject": "journal"}),
        ),
        (AttentionSubject::Settings, json!({"subject": "settings"})),
        (AttentionSubject::Processes, json!({"subject": "processes"})),
    ];

    for (subject, fields_of_the_subject) in subjects_and_their_fields {
        let item = ListedAttention {
            subject,
            number: 43,
            step: None,
            reason: AttentionReason::ForeignLines,
            question: "Have you looked at what was found?".to_owned(),
            options: Vec::new(),
            recommended: None,
            rationale: None,
            output: None,
        };
        let mut expected = json!({
            "number": 43,
            "reason": "foreign_lines",
            "question": "Have you looked at what was found?",
            "options": [],
        });
        expected
            .as_object_mut()
            .unwrap()
            .extend(fields_of_the_subject.as_object().unwrap().clone());

        let json = serde_json::to_value(&item).unwrap();

        assert_eq!(json, expected);
        assert_eq!(
            serde_json::from_value::<ListedAttention>(json).unwrap(),
            item
        );
    }
}

fn restoration_with(stack: Option<StackFate>) -> Restoration {
    Restoration {
        restored: "refs/checkpoints/1/2".to_owned(),
        saved_before_the_restore: "refs/checkpoints/1/before-restore-41".to_owned(),
        saving_event: 41,
        stack,
    }
}

#[test]
fn a_restoration_names_both_restore_points_and_the_saving_event() {
    let restoration = restoration_with(None);
    let json = json!({
        "restored": "refs/checkpoints/1/2",
        "saved_before_the_restore": "refs/checkpoints/1/before-restore-41",
        "saving_event": 41,
    });

    assert_eq!(serde_json::to_value(&restoration).unwrap(), json);
    assert_eq!(
        serde_json::from_value::<Restoration>(json).unwrap(),
        restoration
    );
}

#[test]
fn a_restoration_tells_the_fate_of_the_stack() {
    for (stack, written) in [
        (
            StackFate::Returning {
                to: StackMoment::StartOfStep("implement".to_owned()),
            },
            json!({ "fate": "returning", "to": { "start_of_step": "implement" } }),
        ),
        (
            StackFate::Returning {
                to: StackMoment::BeforeRestore(30),
            },
            json!({ "fate": "returning", "to": { "before_restore": 30 } }),
        ),
        (
            StackFate::LeftAsItWas {
                reason: ReasonToLeaveTheStack::NeverSavedByTheTask,
            },
            json!({ "fate": "left_as_it_was", "reason": "never_saved_by_the_task" }),
        ),
        (
            StackFate::LeftAsItWas {
                reason: ReasonToLeaveTheStack::NotSavedForThePoint,
            },
            json!({ "fate": "left_as_it_was", "reason": "not_saved_for_the_point" }),
        ),
    ] {
        let restoration = restoration_with(Some(stack));

        let json = serde_json::to_value(&restoration).unwrap();

        assert_eq!(json["stack"], written);
        assert_eq!(
            serde_json::from_value::<Restoration>(json).unwrap(),
            restoration
        );
    }
}
