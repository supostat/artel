use artel_proto::{
    AttentionReason, ChoiceAboutProcesses, Event, EventKind, MessageDelivery, Occurrence,
    PermissionOption, StepMode,
};
use jiff::Timestamp;
use serde_json::{Value, json};

fn written_and_read_back(kind: EventKind) -> Value {
    let time: Timestamp = "2026-12-23T18:45:00Z".parse().unwrap();
    let occurrence = Occurrence {
        task: Some(7),
        ..Occurrence::new(time, kind)
    };
    let event = Event::new(42, "demo", occurrence, None);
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
fn every_reason_of_attention_is_written_in_snake_case() {
    for (reason, written) in [
        (AttentionReason::Approval, "approval"),
        (AttentionReason::AgentQuestion, "agent_question"),
        (AttentionReason::Permission, "permission"),
        (AttentionReason::Blocked, "blocked"),
        (AttentionReason::AttemptCeiling, "attempt_ceiling"),
        (AttentionReason::ReturnCeiling, "return_ceiling"),
        (AttentionReason::CopySetupFailed, "copy_setup_failed"),
        (AttentionReason::NoAgentEngaged, "no_agent_engaged"),
        (AttentionReason::NoReadySignal, "no_ready_signal"),
        (AttentionReason::TurnTimedOut, "turn_timed_out"),
        (AttentionReason::TurnsKeepFailing, "turns_keep_failing"),
        (AttentionReason::SignInRequired, "sign_in_required"),
        (AttentionReason::ProviderUnavailable, "provider_unavailable"),
        (AttentionReason::GateProtection, "gate_protection"),
        (AttentionReason::BaseGateRed, "base_gate_red"),
        (AttentionReason::ConditionUnknown, "condition_unknown"),
        (
            AttentionReason::StackSnapshotFailed,
            "stack_snapshot_failed",
        ),
        (AttentionReason::RestoreHeld, "restore_held"),
        (AttentionReason::StackRestoreFailed, "stack_restore_failed"),
        (AttentionReason::BranchNotReady, "branch_not_ready"),
        (AttentionReason::BranchBehind, "branch_behind"),
        (AttentionReason::ForeignLines, "foreign_lines"),
        (AttentionReason::UnverifiedJournal, "unverified_journal"),
        (AttentionReason::UnacceptedFiles, "unaccepted_files"),
        (AttentionReason::AgentKeeperLost, "agent_keeper_lost"),
    ] {
        let json = written_and_read_back(EventKind::AttentionRaised { reason });

        assert_eq!(
            kind_fields(&json),
            json!({ "type": "attention_raised", "reason": written })
        );
    }
}

#[test]
fn answer_to_attention_carries_the_chosen_option_or_a_text() {
    let chosen = written_and_read_back(EventKind::AttentionResolved {
        raised: 40,
        choice: Some("2".to_owned()),
        text: None,
    });
    let written_in_words = written_and_read_back(EventKind::AttentionResolved {
        raised: 40,
        choice: None,
        text: Some("Возьми курсор из заголовка.".to_owned()),
    });

    assert_eq!(
        kind_fields(&chosen),
        json!({ "type": "attention_resolved", "raised": 40, "choice": "2" })
    );
    assert_eq!(
        kind_fields(&written_in_words),
        json!({
            "type": "attention_resolved",
            "raised": 40,
            "text": "Возьми курсор из заголовка.",
        })
    );
}

#[test]
fn answer_about_the_left_processes_carries_the_choice_and_the_ended_ones() {
    let ended = written_and_read_back(EventKind::LeftProcessesDecided {
        choice: ChoiceAboutProcesses::End,
        ended: vec![4242, 4243],
    });

    assert_eq!(
        kind_fields(&ended),
        json!({ "type": "left_processes_decided", "choice": "end", "ended": [4242, 4243] })
    );
    for (choice, written) in [
        (ChoiceAboutProcesses::Leave, "leave"),
        (ChoiceAboutProcesses::Continue, "continue"),
    ] {
        let json = written_and_read_back(EventKind::LeftProcessesDecided {
            choice,
            ended: Vec::new(),
        });

        assert_eq!(
            kind_fields(&json),
            json!({ "type": "left_processes_decided", "choice": written })
        );
    }
}

#[test]
fn question_of_the_agent_carries_its_options_recommendation_and_rationale() {
    let full = written_and_read_back(EventKind::ToolAsk {
        question: "Где хранить курсор?".to_owned(),
        options: vec!["В заголовке".to_owned(), "В теле".to_owned()],
        recommended: Some("В заголовке".to_owned()),
        rationale: Some("Так делает соседний поток.".to_owned()),
    });
    let bare = written_and_read_back(EventKind::ToolAsk {
        question: "Что дальше?".to_owned(),
        options: Vec::new(),
        recommended: None,
        rationale: None,
    });

    assert_eq!(
        kind_fields(&full),
        json!({
            "type": "tool_ask",
            "question": "Где хранить курсор?",
            "options": ["В заголовке", "В теле"],
            "recommended": "В заголовке",
            "rationale": "Так делает соседний поток.",
        })
    );
    assert_eq!(
        kind_fields(&bare),
        json!({ "type": "tool_ask", "question": "Что дальше?", "options": [] })
    );
}

#[test]
fn permission_request_carries_the_options_of_the_agent_as_they_are() {
    let json = written_and_read_back(EventKind::PermissionRequested {
        request: "request-3".to_owned(),
        description: "Write /etc/hosts".to_owned(),
        options: vec![
            PermissionOption {
                id: "allow".to_owned(),
                name: "Allow once".to_owned(),
                kind: "allow_once".to_owned(),
            },
            PermissionOption {
                id: "reject".to_owned(),
                name: "Reject".to_owned(),
                kind: "reject_once".to_owned(),
            },
        ],
    });

    assert_eq!(
        kind_fields(&json),
        json!({
            "type": "permission_requested",
            "request": "request-3",
            "description": "Write /etc/hosts",
            "options": [
                { "id": "allow", "name": "Allow once", "kind": "allow_once" },
                { "id": "reject", "name": "Reject", "kind": "reject_once" },
            ],
        })
    );
}

#[test]
fn message_mode_and_stop_kinds_carry_their_own_fields() {
    let kinds_and_fields = [
        (
            EventKind::MessageQueued {
                delivery: MessageDelivery::AfterTurn,
            },
            json!({ "type": "message_queued", "delivery": "after_turn" }),
        ),
        (
            EventKind::MessageQueued {
                delivery: MessageDelivery::Now,
            },
            json!({ "type": "message_queued", "delivery": "now" }),
        ),
        (
            EventKind::MessageEdited { message: 12 },
            json!({ "type": "message_edited", "message": 12 }),
        ),
        (
            EventKind::MessageRemoved { message: 12 },
            json!({ "type": "message_removed", "message": 12 }),
        ),
        (
            EventKind::MessageDelivered { message: 12 },
            json!({ "type": "message_delivered", "message": 12 }),
        ),
        (
            EventKind::ModeSwitched {
                mode: StepMode::Dialog,
            },
            json!({ "type": "mode_switched", "mode": "dialog" }),
        ),
        (
            EventKind::PermissionDecided {
                request: "request-3".to_owned(),
                option: "allow".to_owned(),
            },
            json!({ "type": "permission_decided", "request": "request-3", "option": "allow" }),
        ),
        (
            EventKind::ToolBlocked {
                reason: "Нет доступа к базе.".to_owned(),
            },
            json!({ "type": "tool_blocked", "reason": "Нет доступа к базе." }),
        ),
        (EventKind::ToolStepDone, json!({ "type": "tool_step_done" })),
        (EventKind::TurnStopped, json!({ "type": "turn_stopped" })),
        (
            EventKind::GateCancelled,
            json!({ "type": "gate_cancelled" }),
        ),
        (
            EventKind::ToolsConnected,
            json!({ "type": "tools_connected" }),
        ),
    ];

    for (kind, fields) in kinds_and_fields {
        let json = written_and_read_back(kind);

        assert_eq!(kind_fields(&json), fields);
    }
}
