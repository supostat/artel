use artel_proto::{
    AcceptedWork, Approval, AttentionReason, BranchCommit, BranchLag, CheckKind, CheckedBranch,
    ContinuedTask, CopyScript, Event, EventKind, FinishedSync, Occurrence, ProviderFailure,
    RestorePoint, SavedWork, SignalSource, StepLeave, StepMode, SyncMethod, SyncPolicy, TaskFinish,
    TaskOutcome, TaskStep, UncommittedWork, WrittenRemark,
};
use jiff::Timestamp;
use serde_json::{Value, json};

fn event_of_task_seven(kind: EventKind) -> Event {
    let time: Timestamp = "2026-12-23T18:45:00Z".parse().unwrap();
    let occurrence = Occurrence {
        task: Some(7),
        ..Occurrence::new(time, kind)
    };
    Event::new(42, "demo", occurrence, None)
}

fn written_and_read_back(kind: EventKind) -> Value {
    let event = event_of_task_seven(kind);
    let json = serde_json::to_value(event.clone()).unwrap();
    let read_back: Event = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(read_back, event);
    json
}

fn kind_fields(json: &Value) -> Value {
    let mut fields = json.as_object().unwrap().clone();
    for envelope_field in ["v", "seq", "time", "project", "task"] {
        fields.remove(envelope_field);
    }
    Value::Object(fields)
}

#[test]
fn task_created_carries_its_steps_whole() {
    let json = written_and_read_back(EventKind::TaskCreated {
        title: "Подписка с курсором".to_owned(),
        workflow: "feature".to_owned(),
        steps: vec![
            TaskStep {
                id: "implement".to_owned(),
                instruction: "Реализуй.".to_owned(),
                mode: StepMode::Auto,
                role: "implement".to_owned(),
                when: vec!["test -d migrations".to_owned()],
                gate: vec!["cargo test".to_owned()],
                quick: vec!["make quick".to_owned()],
                approval: None,
                return_step: "implement".to_owned(),
                max_returns: None,
                max_attempts: 3,
                gate_timeout_milliseconds: Some(1_800_000),
            },
            TaskStep {
                id: "review".to_owned(),
                instruction: "Покажи результат.".to_owned(),
                mode: StepMode::Dialog,
                role: "review".to_owned(),
                when: Vec::new(),
                gate: Vec::new(),
                quick: Vec::new(),
                approval: Some(Approval::Always),
                return_step: "implement".to_owned(),
                max_returns: Some(2),
                max_attempts: 3,
                gate_timeout_milliseconds: None,
            },
        ],
        protect: vec!["tests/**".to_owned()],
        base_gate: vec!["make test".to_owned()],
        count: Some("make count".to_owned()),
        finish: Some(TaskFinish::Branch),
        sync: Some(SyncPolicy::Merge),
        branch: Some("feature/login".to_owned()),
        continues: Some(ContinuedTask {
            task: 3,
            copy_of_task: Some(2),
            saved_work: Some(SavedWork {
                checkpoint: "refs/checkpoints/2/before-reopening-40".to_owned(),
                uncommitted: UncommittedWork::CarriedOver,
            }),
            accepted_work: Some(AcceptedWork {
                commit: Some("0a1b2c".to_owned()),
                tests: Some(12),
                main_commits_not_counted: vec!["9f8e7d".to_owned()],
            }),
        }),
        remarks: vec![
            WrittenRemark {
                text: "Курсор теряется.".to_owned(),
                file: Some("src/journal.rs".to_owned()),
                line: Some(42),
            },
            WrittenRemark {
                text: "Нет теста на обрыв.".to_owned(),
                file: None,
                line: None,
            },
        ],
        stack_state: true,
    });

    assert_eq!(
        kind_fields(&json),
        json!({
            "type": "task_created",
            "title": "Подписка с курсором",
            "workflow": "feature",
            "steps": [
                {
                    "id": "implement",
                    "instruction": "Реализуй.",
                    "mode": "auto",
                    "role": "implement",
                    "when": ["test -d migrations"],
                    "gate": ["cargo test"],
                    "quick": ["make quick"],
                    "return_step": "implement",
                    "max_attempts": 3,
                    "timeout": 1_800_000,
                },
                {
                    "id": "review",
                    "instruction": "Покажи результат.",
                    "mode": "dialog",
                    "role": "review",
                    "gate": [],
                    "approve": "always",
                    "return_step": "implement",
                    "max_returns": 2,
                    "max_attempts": 3,
                },
            ],
            "protect": ["tests/**"],
            "base_gate": ["make test"],
            "count": "make count",
            "finish": "branch",
            "sync": "merge",
            "branch": "feature/login",
            "continues": {
                "task": 3,
                "copy_of_task": 2,
                "saved_work": {
                    "checkpoint": "refs/checkpoints/2/before-reopening-40",
                    "uncommitted": "carried_over",
                },
                "accepted_work": {
                    "commit": "0a1b2c",
                    "tests": 12,
                    "main_commits_not_counted": ["9f8e7d"],
                },
            },
            "remarks": [
                { "text": "Курсор теряется.", "file": "src/journal.rs", "line": 42 },
                { "text": "Нет теста на обрыв." },
            ],
            "stack_state": true,
        })
    );
}

#[test]
fn changed_steps_are_written_whole() {
    let json = written_and_read_back(EventKind::StepsChanged {
        steps: vec![TaskStep {
            id: "implement".to_owned(),
            instruction: "Реализуй.".to_owned(),
            mode: StepMode::Auto,
            role: "implement".to_owned(),
            when: Vec::new(),
            gate: vec!["make test".to_owned()],
            quick: Vec::new(),
            approval: None,
            return_step: "implement".to_owned(),
            max_returns: None,
            max_attempts: 5,
            gate_timeout_milliseconds: None,
        }],
    });

    assert_eq!(
        kind_fields(&json),
        json!({
            "type": "steps_changed",
            "steps": [
                {
                    "id": "implement",
                    "instruction": "Реализуй.",
                    "mode": "auto",
                    "role": "implement",
                    "gate": ["make test"],
                    "return_step": "implement",
                    "max_attempts": 5,
                },
            ],
        })
    );
}

#[test]
fn continued_task_is_written_with_only_what_was_taken_over_from_it() {
    let continues_only = ContinuedTask {
        task: 3,
        copy_of_task: None,
        saved_work: None,
        accepted_work: None,
    };
    let abandoned_before_anything_was_accepted = ContinuedTask {
        accepted_work: Some(AcceptedWork {
            commit: None,
            tests: None,
            main_commits_not_counted: Vec::new(),
        }),
        ..continues_only.clone()
    };

    for (continued_task, written) in [
        (continues_only, json!({ "task": 3 })),
        (
            abandoned_before_anything_was_accepted,
            json!({ "task": 3, "accepted_work": {} }),
        ),
    ] {
        assert_eq!(serde_json::to_value(&continued_task).unwrap(), written);
        assert_eq!(
            serde_json::from_value::<ContinuedTask>(written).unwrap(),
            continued_task
        );
    }
}

#[test]
fn every_policy_of_the_sync_is_written_by_the_name_it_has_in_the_settings() {
    for (policy, written) in [
        (SyncPolicy::Rebase, "rebase"),
        (SyncPolicy::Merge, "merge"),
        (SyncPolicy::Ask, "ask"),
    ] {
        let json = written_and_read_back(EventKind::TaskCreated {
            title: "Подписка с курсором".to_owned(),
            workflow: "feature".to_owned(),
            steps: Vec::new(),
            protect: Vec::new(),
            base_gate: Vec::new(),
            count: None,
            finish: Some(TaskFinish::Branch),
            sync: Some(policy),
            branch: None,
            continues: None,
            remarks: Vec::new(),
            stack_state: false,
        });

        assert_eq!(json["sync"], written);
    }
}

#[test]
fn task_created_by_an_earlier_version_reads_as_a_task_on_a_new_branch_that_continues_nothing() {
    let written_by_an_earlier_version = json!({
        "type": "task_created",
        "title": "Подписка с курсором",
        "workflow": "feature",
        "steps": [],
    });

    let read: EventKind = serde_json::from_value(written_by_an_earlier_version.clone()).unwrap();

    assert_eq!(
        read,
        EventKind::TaskCreated {
            title: "Подписка с курсором".to_owned(),
            workflow: "feature".to_owned(),
            steps: Vec::new(),
            protect: Vec::new(),
            base_gate: Vec::new(),
            count: None,
            finish: None,
            sync: None,
            branch: None,
            continues: None,
            remarks: Vec::new(),
            stack_state: false,
        }
    );
    assert_eq!(
        serde_json::to_value(read).unwrap(),
        written_by_an_earlier_version
    );
}

#[test]
fn task_closed_carries_its_outcome_counts_and_times() {
    let json = written_and_read_back(EventKind::TaskClosed {
        outcome: TaskOutcome::Abandoned,
        steps: 2,
        returns: 1,
        agent_milliseconds: 40_000,
        human_wait_milliseconds: 10_000,
    });

    assert_eq!(
        kind_fields(&json),
        json!({
            "type": "task_closed",
            "outcome": "abandoned",
            "steps": 2,
            "returns": 1,
            "agent_time": 40_000,
            "human_wait": 10_000,
        })
    );
}

#[test]
fn step_and_turn_kinds_without_fields_are_written_as_their_type_alone() {
    for (kind, type_name) in [
        (EventKind::DaemonStarted, "daemon_started"),
        (EventKind::StepEntered, "step_entered"),
        (EventKind::StepPassed, "step_passed"),
        (
            EventKind::StepSkipped {
                unmet_condition: None,
            },
            "step_skipped",
        ),
        (EventKind::TaskPaused, "task_paused"),
        (EventKind::TaskResumed, "task_resumed"),
        (EventKind::TurnStarted, "turn_started"),
        (EventKind::TurnTimedOut, "turn_timed_out"),
        (
            EventKind::TurnInterrupted {
                failure: None,
                next_agent: None,
                next_turn_at: None,
            },
            "turn_interrupted",
        ),
        (EventKind::ProviderPauseEnded, "provider_pause_ended"),
        (EventKind::StepApproved, "step_approved"),
        (EventKind::StepRejected, "step_rejected"),
    ] {
        let json = written_and_read_back(kind);

        assert_eq!(kind_fields(&json), json!({ "type": type_name }));
    }
}

#[test]
fn step_skipped_by_its_condition_names_the_command_that_was_not_met() {
    let json = written_and_read_back(EventKind::StepSkipped {
        unmet_condition: Some("test -d migrations".to_owned()),
    });

    assert_eq!(
        kind_fields(&json),
        json!({ "type": "step_skipped", "unmet_condition": "test -d migrations" })
    );
}

#[test]
fn turn_interrupted_by_the_provider_carries_the_failure_and_what_follows_it() {
    let kinds_and_fields = [
        (
            EventKind::TurnInterrupted {
                failure: Some(ProviderFailure::SignInRequired),
                next_agent: None,
                next_turn_at: None,
            },
            json!({ "type": "turn_interrupted", "failure": "sign_in_required" }),
        ),
        (
            EventKind::TurnInterrupted {
                failure: Some(ProviderFailure::ProviderUnavailable),
                next_agent: Some("codex".to_owned()),
                next_turn_at: None,
            },
            json!({
                "type": "turn_interrupted",
                "failure": "provider_unavailable",
                "next_agent": "codex",
            }),
        ),
        (
            EventKind::TurnInterrupted {
                failure: Some(ProviderFailure::ProviderUnavailable),
                next_agent: None,
                next_turn_at: Some("2026-12-23T18:45:30Z".parse().unwrap()),
            },
            json!({
                "type": "turn_interrupted",
                "failure": "provider_unavailable",
                "next_turn_at": "2026-12-23T18:45:30Z",
            }),
        ),
    ];

    for (kind, fields) in kinds_and_fields {
        let json = written_and_read_back(kind);

        assert_eq!(kind_fields(&json), fields);
    }
}

#[test]
fn signal_gate_and_copy_kinds_carry_their_own_fields() {
    let kinds_and_fields = [
        (
            EventKind::StepReturned {
                to: "implement".to_owned(),
            },
            json!({ "type": "step_returned", "to": "implement" }),
        ),
        (
            EventKind::CopyScriptFinished {
                script: CopyScript::Teardown,
                exit_code: Some(0),
                timed_out: false,
            },
            json!({ "type": "copy_script_finished", "script": "teardown", "exit_code": 0 }),
        ),
        (
            EventKind::SessionOpened {
                session: "session-1".to_owned(),
            },
            json!({ "type": "session_opened", "session": "session-1" }),
        ),
        (
            EventKind::TurnEnded {
                stop_reason: "end_turn".to_owned(),
            },
            json!({ "type": "turn_ended", "stop_reason": "end_turn" }),
        ),
        (
            EventKind::ReadySignalled {
                source: SignalSource::Human,
            },
            json!({ "type": "ready_signalled", "source": "human" }),
        ),
        (
            EventKind::GateCommandFinished {
                command: "cargo test".to_owned(),
                exit_code: Some(101),
                timed_out: false,
            },
            json!({ "type": "gate_command_finished", "command": "cargo test", "exit_code": 101 }),
        ),
        (
            EventKind::GateCommandFinished {
                command: "cargo test".to_owned(),
                exit_code: None,
                timed_out: true,
            },
            json!({ "type": "gate_command_finished", "command": "cargo test", "timed_out": true }),
        ),
        (
            EventKind::CopyScriptFinished {
                script: CopyScript::Setup,
                exit_code: None,
                timed_out: true,
            },
            json!({ "type": "copy_script_finished", "script": "setup", "timed_out": true }),
        ),
        (
            EventKind::GateFinished { passed: false },
            json!({ "type": "gate_finished", "passed": false }),
        ),
        (
            EventKind::AttentionRaised {
                reason: AttentionReason::AttemptCeiling,
            },
            json!({ "type": "attention_raised", "reason": "attempt_ceiling" }),
        ),
        (
            EventKind::AttentionResolved {
                raised: 40,
                choice: Some("continue".to_owned()),
                text: None,
            },
            json!({ "type": "attention_resolved", "raised": 40, "choice": "continue" }),
        ),
    ];

    for (kind, fields) in kinds_and_fields {
        let json = written_and_read_back(kind);

        assert_eq!(kind_fields(&json), fields);
    }
}

#[test]
fn check_kinds_name_the_check_and_carry_their_own_fields() {
    let kinds_and_fields = [
        (
            EventKind::CheckCommandStarted {
                check: CheckKind::Quick,
                command: "make quick".to_owned(),
                pid: 4242,
                started_at: Some("2026-12-23T18:45:00Z".parse().unwrap()),
            },
            json!({
                "type": "check_command_started",
                "check": "quick",
                "command": "make quick",
                "pid": 4242,
                "started_at": "2026-12-23T18:45:00Z",
            }),
        ),
        (
            EventKind::CheckCommandFinished {
                check: CheckKind::Quick,
                command: "make quick".to_owned(),
                exit_code: Some(2),
                timed_out: false,
                tests: None,
            },
            json!({
                "type": "check_command_finished",
                "check": "quick",
                "command": "make quick",
                "exit_code": 2,
            }),
        ),
        (
            EventKind::CheckCommandFinished {
                check: CheckKind::TestCount,
                command: "make count".to_owned(),
                exit_code: Some(0),
                timed_out: false,
                tests: Some(12),
            },
            json!({
                "type": "check_command_finished",
                "check": "test_count",
                "command": "make count",
                "exit_code": 0,
                "tests": 12,
            }),
        ),
        (
            EventKind::CheckCommandFinished {
                check: CheckKind::Quick,
                command: "make quick".to_owned(),
                exit_code: None,
                timed_out: true,
                tests: None,
            },
            json!({
                "type": "check_command_finished",
                "check": "quick",
                "command": "make quick",
                "timed_out": true,
            }),
        ),
        (
            EventKind::CheckFinished {
                check: CheckKind::Quick,
                passed: false,
            },
            json!({ "type": "check_finished", "check": "quick", "passed": false }),
        ),
        (
            EventKind::CheckCancelled {
                check: CheckKind::Quick,
            },
            json!({ "type": "check_cancelled", "check": "quick" }),
        ),
        (
            EventKind::CheckCancelled {
                check: CheckKind::BaseGate,
            },
            json!({ "type": "check_cancelled", "check": "base_gate" }),
        ),
        (
            EventKind::CheckCommandFinished {
                check: CheckKind::Condition,
                command: "test -d migrations".to_owned(),
                exit_code: Some(1),
                timed_out: false,
                tests: None,
            },
            json!({
                "type": "check_command_finished",
                "check": "condition",
                "command": "test -d migrations",
                "exit_code": 1,
            }),
        ),
        (
            EventKind::CheckCommandStarted {
                check: CheckKind::StackSnapshot,
                command: "make dump".to_owned(),
                pid: 4242,
                started_at: None,
            },
            json!({
                "type": "check_command_started",
                "check": "stack_snapshot",
                "command": "make dump",
                "pid": 4242,
            }),
        ),
        (
            EventKind::CheckFinished {
                check: CheckKind::StackSnapshot,
                passed: true,
            },
            json!({ "type": "check_finished", "check": "stack_snapshot", "passed": true }),
        ),
        (
            EventKind::CheckCancelled {
                check: CheckKind::StackSnapshot,
            },
            json!({ "type": "check_cancelled", "check": "stack_snapshot" }),
        ),
        (
            EventKind::CheckCommandFinished {
                check: CheckKind::StackRestore,
                command: "make load".to_owned(),
                exit_code: None,
                timed_out: true,
                tests: None,
            },
            json!({
                "type": "check_command_finished",
                "check": "stack_restore",
                "command": "make load",
                "timed_out": true,
            }),
        ),
        (
            EventKind::CheckFinished {
                check: CheckKind::StackRestore,
                passed: false,
            },
            json!({ "type": "check_finished", "check": "stack_restore", "passed": false }),
        ),
    ];

    for (kind, fields) in kinds_and_fields {
        let json = written_and_read_back(kind);

        assert_eq!(kind_fields(&json), fields);
    }
}

#[test]
fn copy_checkpoint_and_gate_start_kinds_carry_their_own_fields() {
    let kinds_and_fields = [
        (
            EventKind::CopyCreated {
                directory: "/copies/demo-7".to_owned(),
                branch: "task/7-add-the-cursor".to_owned(),
                base: "0a1b2c".to_owned(),
                base_branch: Some("refs/heads/main".to_owned()),
            },
            json!({
                "type": "copy_created",
                "directory": "/copies/demo-7",
                "branch": "task/7-add-the-cursor",
                "base": "0a1b2c",
                "base_branch": "refs/heads/main",
            }),
        ),
        (
            EventKind::CopyRemoved {
                directory: "/copies/demo-7".to_owned(),
                after_days: None,
                checkpoint: None,
            },
            json!({ "type": "copy_removed", "directory": "/copies/demo-7" }),
        ),
        (
            EventKind::CopyRemoved {
                directory: "/copies/demo-7".to_owned(),
                after_days: Some(7),
                checkpoint: None,
            },
            json!({ "type": "copy_removed", "directory": "/copies/demo-7", "after_days": 7 }),
        ),
        (
            EventKind::CopyRemoved {
                directory: "/copies/demo-7".to_owned(),
                after_days: Some(7),
                checkpoint: Some("refs/checkpoints/7/before-removal".to_owned()),
            },
            json!({
                "type": "copy_removed",
                "directory": "/copies/demo-7",
                "after_days": 7,
                "checkpoint": "refs/checkpoints/7/before-removal",
            }),
        ),
        (
            EventKind::CopyKept {
                reason: "the working copy is in the middle of `git rebase`".to_owned(),
            },
            json!({
                "type": "copy_kept",
                "reason": "the working copy is in the middle of `git rebase`",
            }),
        ),
        (
            EventKind::CheckpointSaved {
                reference: "refs/checkpoints/7/3".to_owned(),
                commit: None,
            },
            json!({ "type": "checkpoint_saved", "reference": "refs/checkpoints/7/3" }),
        ),
        (
            EventKind::CheckpointSaved {
                reference: "refs/checkpoints/7/3".to_owned(),
                commit: Some("0a1b2c".to_owned()),
            },
            json!({
                "type": "checkpoint_saved",
                "reference": "refs/checkpoints/7/3",
                "commit": "0a1b2c",
            }),
        ),
        (
            EventKind::StepChecked {
                commit: "0a1b2c".to_owned(),
                protected_files: Vec::new(),
                uncommitted: None,
            },
            json!({ "type": "step_checked", "commit": "0a1b2c" }),
        ),
        (
            EventKind::StepChecked {
                commit: "0a1b2c".to_owned(),
                protected_files: vec!["tests/login.rs".to_owned()],
                uncommitted: Some(vec!["report.txt".to_owned()]),
            },
            json!({
                "type": "step_checked",
                "commit": "0a1b2c",
                "protected_files": ["tests/login.rs"],
                "uncommitted": ["report.txt"],
            }),
        ),
        (
            EventKind::StepChecked {
                commit: "0a1b2c".to_owned(),
                protected_files: Vec::new(),
                uncommitted: Some(Vec::new()),
            },
            json!({ "type": "step_checked", "commit": "0a1b2c", "uncommitted": [] }),
        ),
        (
            EventKind::BranchChecked(CheckedBranch {
                current_branch: Some("task/7-cursor".to_owned()),
                unfinished_operation: Some("rebase".to_owned()),
                uncommitted: vec!["src/app.rs".to_owned(), "notes/".to_owned()],
                commits: vec![
                    BranchCommit {
                        commit: "3d4e5f".to_owned(),
                        author: "Human".to_owned(),
                        subject: "Start the cursor".to_owned(),
                        earlier: true,
                    },
                    BranchCommit {
                        commit: "0a1b2c".to_owned(),
                        author: "Agent".to_owned(),
                        subject: "Add the cursor".to_owned(),
                        earlier: false,
                    },
                ],
                lag: Some(BranchLag {
                    main_commit: "9f8e7d".to_owned(),
                    commits_behind: 2,
                }),
            }),
            json!({
                "type": "branch_checked",
                "current_branch": "task/7-cursor",
                "unfinished_operation": "rebase",
                "uncommitted": ["src/app.rs", "notes/"],
                "commits": [
                    {
                        "commit": "3d4e5f",
                        "author": "Human",
                        "subject": "Start the cursor",
                        "earlier": true,
                    },
                    { "commit": "0a1b2c", "author": "Agent", "subject": "Add the cursor" },
                ],
                "lag": { "main_commit": "9f8e7d", "commits_behind": 2 },
            }),
        ),
        (
            EventKind::BranchChecked(CheckedBranch::default()),
            json!({ "type": "branch_checked" }),
        ),
        (
            EventKind::CheckpointRestored {
                reference: "refs/checkpoints/7/before-restore-41".to_owned(),
            },
            json!({
                "type": "checkpoint_restored",
                "reference": "refs/checkpoints/7/before-restore-41",
            }),
        ),
        (
            EventKind::RestoreRequested {
                to: RestorePoint::BeforeTurn(3),
            },
            json!({ "type": "restore_requested", "to": { "before_turn": 3 } }),
        ),
        (
            EventKind::RestoreRequested {
                to: RestorePoint::BeforeRestore(41),
            },
            json!({ "type": "restore_requested", "to": { "before_restore": 41 } }),
        ),
        (
            EventKind::RestoreCancelled,
            json!({ "type": "restore_cancelled" }),
        ),
        (
            EventKind::GateStarted {
                command: "make check".to_owned(),
                pid: 4242,
                started_at: Some("2026-12-23T18:45:00Z".parse().unwrap()),
            },
            json!({
                "type": "gate_started",
                "command": "make check",
                "pid": 4242,
                "started_at": "2026-12-23T18:45:00Z",
            }),
        ),
        (
            EventKind::GateStarted {
                command: "make check".to_owned(),
                pid: 4242,
                started_at: None,
            },
            json!({ "type": "gate_started", "command": "make check", "pid": 4242 }),
        ),
    ];

    for (kind, fields) in kinds_and_fields {
        let json = written_and_read_back(kind);

        assert_eq!(kind_fields(&json), fields);
    }
}

#[test]
fn sync_kinds_carry_their_process_their_point_and_their_outcome() {
    let kinds_and_fields = [
        (
            EventKind::BranchSyncStarted {
                method: SyncMethod::Rebase,
                main_commit: "9f8e7d".to_owned(),
                after_event: 41,
                pid: 4242,
                started_at: Some("2026-12-23T18:44:59Z".parse().unwrap()),
            },
            json!({
                "type": "branch_sync_started",
                "method": "rebase",
                "main_commit": "9f8e7d",
                "after_event": 41,
                "pid": 4242,
                "started_at": "2026-12-23T18:44:59Z",
            }),
        ),
        (
            EventKind::BranchSyncCancelled,
            json!({ "type": "branch_sync_cancelled" }),
        ),
        (
            EventKind::BranchSyncFinished(FinishedSync::Synchronized {
                commit: "0a1b2c".to_owned(),
            }),
            json!({
                "type": "branch_sync_finished",
                "outcome": "synchronized",
                "commit": "0a1b2c",
            }),
        ),
        (
            EventKind::BranchSyncFinished(FinishedSync::Undone {
                conflicting_files: vec!["src/app.rs".to_owned()],
                timed_out: false,
            }),
            json!({
                "type": "branch_sync_finished",
                "outcome": "undone",
                "conflicting_files": ["src/app.rs"],
            }),
        ),
        (
            EventKind::BranchSyncFinished(FinishedSync::Undone {
                conflicting_files: Vec::new(),
                timed_out: true,
            }),
            json!({ "type": "branch_sync_finished", "outcome": "undone", "timed_out": true }),
        ),
        (
            EventKind::BranchSyncFinished(FinishedSync::Stopped),
            json!({ "type": "branch_sync_finished", "outcome": "stopped" }),
        ),
    ];

    for (kind, fields) in kinds_and_fields {
        let json = written_and_read_back(kind);

        assert_eq!(kind_fields(&json), fields);
    }
}

#[test]
fn absent_optional_fields_of_a_kind_are_not_written() {
    let kinds_and_fields = [
        (
            EventKind::CopyCreated {
                directory: "/copies/demo-7".to_owned(),
                branch: "task/7-cursor".to_owned(),
                base: "0a1b2c".to_owned(),
                base_branch: None,
            },
            json!({
                "type": "copy_created",
                "directory": "/copies/demo-7",
                "branch": "task/7-cursor",
                "base": "0a1b2c",
            }),
        ),
        (
            EventKind::GateCommandFinished {
                command: "cargo test".to_owned(),
                exit_code: None,
                timed_out: false,
            },
            json!({ "type": "gate_command_finished", "command": "cargo test" }),
        ),
        (
            EventKind::RemarkAdded(WrittenRemark {
                text: "Нет теста на обрыв.".to_owned(),
                file: None,
                line: None,
            }),
            json!({ "type": "remark_added", "text": "Нет теста на обрыв." }),
        ),
        (
            EventKind::AttentionResolved {
                raised: 40,
                choice: None,
                text: None,
            },
            json!({ "type": "attention_resolved", "raised": 40 }),
        ),
    ];

    for (kind, fields) in kinds_and_fields {
        let json = written_and_read_back(kind);

        assert_eq!(kind_fields(&json), fields);
    }
}

#[test]
fn remark_with_a_place_carries_its_file_and_line() {
    let json = written_and_read_back(EventKind::RemarkAdded(WrittenRemark {
        text: "Курсор теряется.".to_owned(),
        file: Some("src/journal.rs".to_owned()),
        line: Some(42),
    }));

    assert_eq!(
        kind_fields(&json),
        json!({
            "type": "remark_added",
            "text": "Курсор теряется.",
            "file": "src/journal.rs",
            "line": 42,
        })
    );
}

#[test]
fn request_to_leave_a_step_says_where_the_task_goes() {
    let leaves_and_fields = [
        (
            StepLeave::Skip,
            json!({ "type": "step_leave_requested", "leave": "skip" }),
        ),
        (
            StepLeave::Return {
                to: "implement".to_owned(),
                remark: Some("Нет теста на обрыв.".to_owned()),
            },
            json!({
                "type": "step_leave_requested",
                "leave": "return",
                "to": "implement",
                "remark": "Нет теста на обрыв.",
            }),
        ),
        (
            StepLeave::Return {
                to: "implement".to_owned(),
                remark: None,
            },
            json!({ "type": "step_leave_requested", "leave": "return", "to": "implement" }),
        ),
    ];

    for (leave, fields) in leaves_and_fields {
        let json = written_and_read_back(EventKind::StepLeaveRequested(leave));

        assert_eq!(kind_fields(&json), fields);
    }
}

#[test]
fn refusal_of_the_operator_channel_names_the_operation_and_whose_process_asked_for_it() {
    let refused = EventKind::OperatorChannelRefused {
        operation: "review.approve".to_owned(),
    };
    let mut event = event_of_task_seven(refused.clone());
    event.occurrence.step = Some("implement".to_owned());
    event.occurrence.role = Some("backend".to_owned());
    event.occurrence.agent = Some("scripted".to_owned());

    let of_the_agent = serde_json::to_value(&event).unwrap();
    let of_a_command_of_the_project = written_and_read_back(refused);

    assert_eq!(
        kind_fields(&of_the_agent),
        json!({
            "type": "operator_channel_refused",
            "operation": "review.approve",
            "step": "implement",
            "role": "backend",
            "agent": "scripted",
        })
    );
    assert_eq!(
        serde_json::from_value::<Event>(of_the_agent).unwrap(),
        event
    );
    assert_eq!(
        kind_fields(&of_a_command_of_the_project),
        json!({"type": "operator_channel_refused", "operation": "review.approve"})
    );
}
