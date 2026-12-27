use artel_proto::{
    BodyReference, CheckedProject, CommandKind, CommandSource, CommandsPoint, Event, EventKind,
    FilesOutsideGitPoint, FixedStackName, FoundCommand, InstructionDifference, InstructionsPoint,
    IsolationPoint, NeedOfAFile, NeededFile, Occurrence, Operation, PointState, QuickPoints,
    ReadinessCancellation, ReadinessReport, ReasonNotChecked, Request, RunPoints,
    RunningReadinessCheck, StackNamePlace, UnreadableSource,
};
use jiff::Timestamp;
use serde_json::{Value, json};

const INVALID_PARAMS: i64 = -32602;

fn time() -> Timestamp {
    "2026-12-27T18:45:00Z".parse().unwrap()
}

fn texts(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| (*text).to_owned()).collect()
}

fn kind_fields_after_a_round_trip(kind: EventKind) -> Value {
    let event = Event::new(3, "demo", Occurrence::new(time(), kind), None);
    let json = serde_json::to_value(event.clone()).unwrap();
    assert_eq!(
        serde_json::from_value::<Event>(json.clone()).unwrap(),
        event
    );
    let mut fields = json.as_object().unwrap().clone();
    for envelope_field in ["v", "seq", "time", "project"] {
        fields.remove(envelope_field);
    }
    Value::Object(fields)
}

fn points_with_every_finding() -> QuickPoints {
    QuickPoints {
        commit: "0a1b2c3".to_owned(),
        uncommitted_files: 2,
        open_tasks: vec![3, 5],
        commands: CommandsPoint {
            state: PointState::Problem,
            gate: vec![FoundCommand {
                command: "make build".to_owned(),
                kinds: vec![CommandKind::Build],
                source: CommandSource::Makefile,
            }],
            quick: texts(&["make lint"]),
            setup: texts(&["npm ci"]),
            missing: vec![CommandKind::Tests, CommandKind::Linter],
            unreadable: vec![UnreadableSource {
                file: "package.json".to_owned(),
                reason: "expected value".to_owned(),
            }],
            build_files_in_subdirectories: texts(&["web/package.json"]),
        },
        files_outside_git: FilesOutsideGitPoint {
            state: PointState::Ok,
            needed: vec![
                NeededFile {
                    path: ".env".to_owned(),
                    need: NeedOfAFile::SampleInGit {
                        sample: ".env.example".to_owned(),
                    },
                },
                NeededFile {
                    path: "local.toml".to_owned(),
                    need: NeedOfAFile::MentionedIn {
                        file: "README.md".to_owned(),
                    },
                },
            ],
            left_out_of_the_copy: texts(&["local.toml"]),
            others: texts(&["notes/"]),
            secrets: texts(&[".env"]),
        },
        instructions: InstructionsPoint {
            state: PointState::Ok,
            files: texts(&["CLAUDE.md"]),
            left_out_of_the_copy: texts(&["CLAUDE.md"]),
            differences: vec![InstructionDifference {
                file: "CLAUDE.md".to_owned(),
                command: "npm test".to_owned(),
            }],
        },
    }
}

fn points_without_findings() -> QuickPoints {
    QuickPoints {
        commit: "0a1b2c3".to_owned(),
        uncommitted_files: 0,
        open_tasks: Vec::new(),
        commands: CommandsPoint {
            state: PointState::Ok,
            gate: Vec::new(),
            quick: Vec::new(),
            setup: Vec::new(),
            missing: Vec::new(),
            unreadable: Vec::new(),
            build_files_in_subdirectories: Vec::new(),
        },
        files_outside_git: FilesOutsideGitPoint {
            state: PointState::Ok,
            needed: Vec::new(),
            left_out_of_the_copy: Vec::new(),
            others: Vec::new(),
            secrets: Vec::new(),
        },
        instructions: InstructionsPoint {
            state: PointState::Ok,
            files: Vec::new(),
            left_out_of_the_copy: Vec::new(),
            differences: Vec::new(),
        },
    }
}

fn points_of_runs(isolation: PointState) -> RunPoints {
    RunPoints {
        timing: PointState::NotChecked {
            reason: ReasonNotChecked::NoCommands,
        },
        repeatability: PointState::NotChecked {
            reason: ReasonNotChecked::NoWorkingCopies,
        },
        isolation: IsolationPoint {
            state: isolation,
            stack_name: None,
        },
    }
}

#[test]
fn every_readiness_operation_is_one_json_rpc_line_and_reads_back() {
    let checked_project = CheckedProject {
        project: "demo".to_owned(),
    };
    let operations_and_methods = [
        (
            Operation::ProjectCheck(checked_project.clone()),
            "project.check",
        ),
        (
            Operation::ProjectCheckStop(checked_project.clone()),
            "project.check_stop",
        ),
        (
            Operation::ProjectReadiness(checked_project),
            "project.readiness",
        ),
    ];

    for (operation, method) in operations_and_methods {
        let request = Request { id: 7, operation };
        let line = request.to_line().unwrap();

        assert!(!line.contains('\n'), "a frame takes exactly one line");
        assert_eq!(
            serde_json::from_str::<Value>(&line).unwrap(),
            json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": method,
                "params": {"project": "demo"},
            })
        );
        assert_eq!(Request::from_line(&line).unwrap(), request);
    }
}

#[test]
fn a_readiness_operation_without_its_project_or_with_an_unknown_field_is_refused() {
    for method in ["project.check", "project.check_stop", "project.readiness"] {
        for params in [json!({}), json!({"project": "demo", "copies": 3})] {
            let line = json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params});

            let refusal = Request::from_line(&line.to_string()).unwrap_err();

            assert_eq!(refusal.id, Some(7));
            assert_eq!(refusal.outcome.unwrap_err().code, INVALID_PARAMS);
        }
    }
}

#[test]
fn the_answers_name_the_event_of_the_start_and_carry_the_whole_report() {
    let running_check = RunningReadinessCheck {
        started_by_event: 12,
        was_already_running: true,
    };
    let report = ReadinessReport {
        finished_at: time(),
        quick: points_with_every_finding(),
        runs: points_of_runs(PointState::Problem),
        draft: "# Draft\n".to_owned(),
    };

    let report_as_json = serde_json::to_value(&report).unwrap();

    assert_eq!(
        serde_json::to_value(running_check).unwrap(),
        json!({"started_by_event": 12, "was_already_running": true})
    );
    assert_eq!(report_as_json["finished_at"], "2026-12-27T18:45:00Z");
    assert_eq!(report_as_json["draft"], "# Draft\n");
    assert_eq!(
        serde_json::from_value::<ReadinessReport>(report_as_json).unwrap(),
        report
    );
}

#[test]
fn the_found_points_are_typed_findings_next_to_the_state_of_their_point() {
    assert_eq!(
        kind_fields_after_a_round_trip(
            EventKind::ReadinessPointsFound(points_with_every_finding())
        ),
        json!({
            "type": "readiness_points_found",
            "commit": "0a1b2c3",
            "uncommitted_files": 2,
            "open_tasks": [3, 5],
            "commands": {
                "state": "problem",
                "gate": [{"command": "make build", "kinds": ["build"], "source": "makefile"}],
                "quick": ["make lint"],
                "setup": ["npm ci"],
                "missing": ["tests", "linter"],
                "unreadable": [{"file": "package.json", "reason": "expected value"}],
                "build_files_in_subdirectories": ["web/package.json"],
            },
            "files_outside_git": {
                "state": "ok",
                "needed": [
                    {
                        "path": ".env",
                        "need": {"kind": "sample_in_git", "sample": ".env.example"},
                    },
                    {
                        "path": "local.toml",
                        "need": {"kind": "mentioned_in", "file": "README.md"},
                    },
                ],
                "left_out_of_the_copy": ["local.toml"],
                "others": ["notes/"],
                "secrets": [".env"],
            },
            "instructions": {
                "state": "ok",
                "files": ["CLAUDE.md"],
                "left_out_of_the_copy": ["CLAUDE.md"],
                "differences": [{"file": "CLAUDE.md", "command": "npm test"}],
            },
        })
    );
}

#[test]
fn points_without_findings_carry_only_their_states() {
    assert_eq!(
        kind_fields_after_a_round_trip(EventKind::ReadinessPointsFound(points_without_findings())),
        json!({
            "type": "readiness_points_found",
            "commit": "0a1b2c3",
            "uncommitted_files": 0,
            "commands": {"state": "ok"},
            "files_outside_git": {"state": "ok"},
            "instructions": {"state": "ok"},
        })
    );
}

#[test]
fn a_point_that_was_not_checked_says_why() {
    let runs = RunPoints {
        isolation: IsolationPoint {
            state: PointState::Problem,
            stack_name: Some(FixedStackName {
                name: "demo".to_owned(),
                place: StackNamePlace::EnvFile,
            }),
        },
        ..points_of_runs(PointState::Ok)
    };

    assert_eq!(
        kind_fields_after_a_round_trip(EventKind::ReadinessFinished(runs)),
        json!({
            "type": "readiness_finished",
            "timing": {"state": "not_checked", "reason": "no_commands"},
            "repeatability": {"state": "not_checked", "reason": "no_working_copies"},
            "isolation": {
                "state": "problem",
                "stack_name": {"name": "demo", "place": {"kind": "env_file"}},
            },
        })
    );
}

#[test]
fn the_start_and_every_reason_of_a_cancellation_are_recorded() {
    let reasons_and_fields = [
        (
            ReadinessCancellation::StoppedByTheHuman,
            json!({"kind": "stopped_by_the_human"}),
        ),
        (
            ReadinessCancellation::LeftByTheDaemon,
            json!({"kind": "left_by_the_daemon"}),
        ),
        (
            ReadinessCancellation::Failed {
                failure: "git failed".to_owned(),
            },
            json!({"kind": "failed", "failure": "git failed"}),
        ),
    ];

    assert_eq!(
        kind_fields_after_a_round_trip(EventKind::ReadinessStarted),
        json!({"type": "readiness_started"})
    );
    for (reason, fields) in reasons_and_fields {
        assert_eq!(
            kind_fields_after_a_round_trip(EventKind::ReadinessCancelled { reason }),
            json!({"type": "readiness_cancelled", "reason": fields})
        );
    }
}

#[test]
fn the_draft_is_the_body_of_the_last_event_and_no_event_belongs_to_a_task() {
    let finished = Event::new(
        9,
        "demo",
        Occurrence::new(
            time(),
            EventKind::ReadinessFinished(points_of_runs(PointState::Ok)),
        ),
        Some(BodyReference::new("2026-12-27/9.txt")),
    );

    let json = serde_json::to_value(finished).unwrap();

    assert_eq!(json["body"], "2026-12-27/9.txt");
    assert_eq!(json.get("task"), None);
}

#[test]
fn one_problem_in_any_point_is_a_problem_of_the_report() {
    let not_checked = PointState::NotChecked {
        reason: ReasonNotChecked::StackNotDescribed,
    };

    assert!(points_with_every_finding().have_a_problem());
    assert!(!points_without_findings().have_a_problem());
    assert!(points_of_runs(PointState::Problem).have_a_problem());
    assert!(!points_of_runs(not_checked).have_a_problem());
}

#[test]
fn a_journal_written_before_the_readiness_check_still_reads() {
    let written_earlier = [
        r#"{"v":1,"seq":1,"time":"2026-12-23T18:45:00Z","project":"demo","type":"project_registered","path":"/work/demo","config_rev":"0a1b2c3"}"#,
        r#"{"v":1,"seq":2,"time":"2026-12-23T18:45:01Z","project":"demo","type":"check_command_started","task":1,"check":"quick","command":"make lint","pid":42}"#,
        r#"{"v":1,"seq":3,"time":"2026-12-23T18:45:02Z","project":"demo","type":"tool_step_done","task":1}"#,
    ];

    let kinds: Vec<EventKind> = written_earlier
        .iter()
        .map(|line| serde_json::from_str::<Event>(line).unwrap().occurrence.kind)
        .collect();

    assert!(matches!(kinds[0], EventKind::ProjectRegistered { .. }));
    assert!(matches!(kinds[1], EventKind::CheckCommandStarted { .. }));
    assert_eq!(kinds[2], EventKind::ToolStepDone);
}
