use artel_proto::{
    BodyReference, CheckKind, CheckStage, CheckedCopy, CheckedProject, CommandKind, CommandSource,
    CommandsPoint, CopiesPoint, CopyProblem, EnvironmentPoint, Event, EventKind, FailedTest,
    FilesOutsideGitPoint, FixedStackName, FoundCommand, InstructionDifference, InstructionsPoint,
    IsolationPoint, MeasuredCommand, MentionedVariable, NeedOfAFile, NeededFile, Occurrence,
    Operation, OutputTail, PlannedRuns, PointState, QuickPoints, ReadinessCancellation,
    ReadinessReport, ReasonNotChecked, RedCommand, RedCommandVerdict, RepeatabilityPoint, Request,
    RunLimits, RunPoints, RunningReadinessCheck, StackNamePlace, TimingPoint, UnreadableSource,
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
        environment: EnvironmentPoint {
            state: PointState::Ok,
            passed: texts(&["HOME", "PATH"]),
            named_but_not_set: texts(&["QUEUE_URL"]),
            not_passed: vec![MentionedVariable {
                name: "DATABASE_URL".to_owned(),
                file: "config/database.yml".to_owned(),
            }],
            may_be_needed: texts(&["HTTPS_PROXY"]),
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
        environment: EnvironmentPoint {
            state: PointState::Ok,
            passed: Vec::new(),
            named_but_not_set: Vec::new(),
            not_passed: Vec::new(),
            may_be_needed: Vec::new(),
        },
    }
}

fn repeatability_without_findings(state: PointState) -> RepeatabilityPoint {
    RepeatabilityPoint {
        state,
        red_commands: Vec::new(),
    }
}

fn points_of_runs(isolation: PointState) -> RunPoints {
    RunPoints {
        copies: copies_not_made(ReasonNotChecked::NoCommands),
        timing: timing_without_runs(PointState::NotChecked {
            reason: ReasonNotChecked::NoCommands,
        }),
        repeatability: repeatability_without_findings(PointState::NotChecked {
            reason: ReasonNotChecked::NoWorkingCopies,
        }),
        isolation: IsolationPoint {
            state: isolation,
            stack_name: None,
            setup_that_passes_only_alone: None,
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
            "environment": {
                "state": "ok",
                "passed": ["HOME", "PATH"],
                "named_but_not_set": ["QUEUE_URL"],
                "not_passed": [{"name": "DATABASE_URL", "file": "config/database.yml"}],
                "may_be_needed": ["HTTPS_PROXY"],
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
            "environment": {"state": "ok"},
        })
    );
}

#[test]
fn points_of_a_report_made_before_the_environment_was_looked_at_say_so() {
    let points: QuickPoints = serde_json::from_value(json!({
        "commit": "0a1b2c3",
        "uncommitted_files": 0,
        "commands": {"state": "ok"},
        "files_outside_git": {"state": "ok"},
        "instructions": {"state": "ok"},
    }))
    .unwrap();

    assert_eq!(
        points,
        QuickPoints {
            environment: EnvironmentPoint {
                state: PointState::NotChecked {
                    reason: ReasonNotChecked::ReportWithoutThePoint,
                },
                ..points_without_findings().environment
            },
            ..points_without_findings()
        }
    );
    assert!(!points.have_a_problem());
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
            setup_that_passes_only_alone: Some("make up".to_owned()),
        },
        ..points_of_runs(PointState::Ok)
    };

    assert_eq!(
        kind_fields_after_a_round_trip(EventKind::ReadinessFinished(runs)),
        json!({
            "type": "readiness_finished",
            "copies": {"state": "not_checked", "reason": "no_commands"},
            "timing": {"state": "not_checked", "reason": "no_commands"},
            "repeatability": {"state": "not_checked", "reason": "no_working_copies"},
            "isolation": {
                "state": "problem",
                "stack_name": {"name": "demo", "place": {"kind": "env_file"}},
                "setup_that_passes_only_alone": "make up",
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
            kind_fields_after_a_round_trip(EventKind::ReadinessCancelled {
                reason,
                copy_problems: Vec::new(),
            }),
            json!({"type": "readiness_cancelled", "reason": fields})
        );
    }
}

fn copies_not_made(reason: ReasonNotChecked) -> CopiesPoint {
    CopiesPoint {
        state: PointState::NotChecked { reason },
        problems: Vec::new(),
        files_only_from_the_draft: Vec::new(),
        setup_only_from_the_draft: Vec::new(),
    }
}

fn timing_without_runs(state: PointState) -> TimingPoint {
    TimingPoint {
        state,
        limits: None,
        commands: Vec::new(),
    }
}

const LIMITS: RunLimits = RunLimits {
    copy_script_milliseconds: 1_800_000,
    gate_command_milliseconds: 900_000,
};

fn measured(
    copy: CheckedCopy,
    stage: CheckStage,
    command: &str,
    duration_milliseconds: u64,
) -> MeasuredCommand {
    MeasuredCommand {
        copy,
        stage,
        command: command.to_owned(),
        exit_code: Some(0),
        timed_out: false,
        tests: None,
        duration_milliseconds,
    }
}

#[test]
fn the_plan_the_stages_and_the_commands_of_the_runs_are_recorded() {
    let planned_runs = PlannedRuns {
        first_copy: "/copies/demo-check-first".to_owned(),
        second_copy: "/copies/demo-check-second".to_owned(),
        setup: texts(&["make up"]),
        gate: texts(&["make test"]),
        teardown: texts(&["make down"]),
        environment_variables: texts(&["DATABASE_URL"]),
        limits: LIMITS,
    };

    assert_eq!(
        kind_fields_after_a_round_trip(EventKind::ReadinessRunsPlanned(planned_runs)),
        json!({
            "type": "readiness_runs_planned",
            "first_copy": "/copies/demo-check-first",
            "second_copy": "/copies/demo-check-second",
            "setup": ["make up"],
            "gate": ["make test"],
            "teardown": ["make down"],
            "environment_variables": ["DATABASE_URL"],
            "limits": {"copy_script": 1_800_000, "gate_command": 900_000},
        })
    );
    for (stage, name) in [
        (CheckStage::Setup, "setup"),
        (CheckStage::SetupAlone, "setup_alone"),
        (CheckStage::Gate, "gate"),
        (CheckStage::QuickCheck, "quick_check"),
        (CheckStage::TestCount, "test_count"),
        (CheckStage::Teardown, "teardown"),
    ] {
        assert_eq!(
            kind_fields_after_a_round_trip(EventKind::ReadinessStageStarted {
                copy: CheckedCopy::Second,
                stage,
            }),
            json!({"type": "readiness_stage_started", "copy": "second", "stage": name})
        );
    }
    assert_eq!(
        kind_fields_after_a_round_trip(EventKind::CheckCommandStarted {
            check: CheckKind::Readiness,
            command: "make test".to_owned(),
            pid: 42,
            started_at: None,
        }),
        json!({
            "type": "check_command_started",
            "check": "readiness",
            "command": "make test",
            "pid": 42,
        })
    );
}

#[test]
fn the_report_carries_the_problems_of_the_copies_and_the_measured_commands() {
    let runs = RunPoints {
        copies: CopiesPoint {
            state: PointState::Problem,
            problems: vec![
                CopyProblem::NotCreated {
                    copy: CheckedCopy::First,
                    failure: "git failed".to_owned(),
                },
                CopyProblem::SetupFailed {
                    copy: CheckedCopy::Second,
                    command: "npm ci".to_owned(),
                },
                CopyProblem::SetupNotRepeatable {
                    command: "make up".to_owned(),
                },
                CopyProblem::TeardownFailed {
                    copy: CheckedCopy::First,
                    command: "make down".to_owned(),
                },
                CopyProblem::NotRemoved {
                    copy: CheckedCopy::First,
                    directory: "/copies/demo-check-first".to_owned(),
                    failure: "busy".to_owned(),
                },
            ],
            files_only_from_the_draft: texts(&[".env"]),
            setup_only_from_the_draft: texts(&["npm ci"]),
        },
        timing: TimingPoint {
            state: PointState::Problem,
            limits: Some(LIMITS),
            commands: vec![
                MeasuredCommand {
                    exit_code: None,
                    timed_out: true,
                    ..measured(CheckedCopy::First, CheckStage::Gate, "make test", 900_050)
                },
                MeasuredCommand {
                    tests: Some(12),
                    ..measured(CheckedCopy::First, CheckStage::TestCount, "make count", 700)
                },
            ],
        },
        ..points_of_runs(PointState::Ok)
    };

    let fields = kind_fields_after_a_round_trip(EventKind::ReadinessFinished(runs));

    assert_eq!(
        fields["copies"],
        json!({
            "state": "problem",
            "problems": [
                {"kind": "not_created", "copy": "first", "failure": "git failed"},
                {"kind": "setup_failed", "copy": "second", "command": "npm ci"},
                {"kind": "setup_not_repeatable", "command": "make up"},
                {"kind": "teardown_failed", "copy": "first", "command": "make down"},
                {
                    "kind": "not_removed",
                    "copy": "first",
                    "directory": "/copies/demo-check-first",
                    "failure": "busy",
                },
            ],
            "files_only_from_the_draft": [".env"],
            "setup_only_from_the_draft": ["npm ci"],
        })
    );
    assert_eq!(
        fields["timing"],
        json!({
            "state": "problem",
            "limits": {"copy_script": 1_800_000, "gate_command": 900_000},
            "commands": [
                {
                    "copy": "first",
                    "stage": "gate",
                    "command": "make test",
                    "timed_out": true,
                    "duration": 900_050,
                },
                {
                    "copy": "first",
                    "stage": "test_count",
                    "command": "make count",
                    "exit_code": 0,
                    "tests": 12,
                    "duration": 700,
                },
            ],
        })
    );
}

#[test]
fn the_report_carries_every_red_command_with_its_verdict_tests_and_outputs() {
    let runs = RunPoints {
        repeatability: RepeatabilityPoint {
            state: PointState::Problem,
            red_commands: vec![
                RedCommand {
                    command: "make test".to_owned(),
                    verdict: RedCommandVerdict::UnstableTests,
                    failed_tests: vec![FailedTest {
                        name: "adds".to_owned(),
                        copies: vec![CheckedCopy::Second],
                    }],
                    output_tails: Vec::new(),
                },
                RedCommand {
                    command: "make lint".to_owned(),
                    verdict: RedCommandVerdict::UnstableCommand {
                        red_copy: CheckedCopy::First,
                    },
                    failed_tests: Vec::new(),
                    output_tails: vec![OutputTail {
                        copy: CheckedCopy::First,
                        text: "one\ntwo".to_owned(),
                    }],
                },
                RedCommand {
                    command: "make build".to_owned(),
                    verdict: RedCommandVerdict::AlwaysRed,
                    failed_tests: Vec::new(),
                    output_tails: Vec::new(),
                },
            ],
        },
        ..points_of_runs(PointState::Ok)
    };

    let fields = kind_fields_after_a_round_trip(EventKind::ReadinessFinished(runs));

    assert_eq!(
        fields["repeatability"],
        json!({
            "state": "problem",
            "red_commands": [
                {
                    "command": "make test",
                    "verdict": "unstable_tests",
                    "failed_tests": [{"name": "adds", "copies": ["second"]}],
                },
                {
                    "command": "make lint",
                    "verdict": "unstable_command",
                    "red_copy": "first",
                    "output_tails": [{"copy": "first", "text": "one\ntwo"}],
                },
                {"command": "make build", "verdict": "always_red"},
            ],
        })
    );
}

#[test]
fn a_copy_script_is_measured_as_a_whole_and_the_gate_by_its_commands() {
    let timing = TimingPoint {
        state: PointState::Ok,
        limits: Some(LIMITS),
        commands: vec![
            measured(CheckedCopy::First, CheckStage::Setup, "one", 300),
            measured(CheckedCopy::First, CheckStage::Setup, "two", 400),
            measured(CheckedCopy::First, CheckStage::Gate, "three", 500),
            measured(CheckedCopy::First, CheckStage::TestCount, "four", 650),
            measured(CheckedCopy::First, CheckStage::QuickCheck, "five", 900),
            measured(CheckedCopy::Second, CheckStage::Setup, "one", 600),
            measured(CheckedCopy::Second, CheckStage::SetupAlone, "one", 650),
            measured(CheckedCopy::Second, CheckStage::Gate, "three", 450),
        ],
    };

    assert_eq!(timing.milliseconds_of_the_longest_copy_script(), 700);
    assert_eq!(timing.milliseconds_of_the_longest_gate_command(), 650);
}

#[test]
fn two_teardowns_of_one_copy_are_two_scripts() {
    let timing = TimingPoint {
        state: PointState::Ok,
        limits: Some(LIMITS),
        commands: vec![
            measured(CheckedCopy::Second, CheckStage::Teardown, "down", 500),
            measured(CheckedCopy::First, CheckStage::Teardown, "down", 400),
            measured(CheckedCopy::Second, CheckStage::Gate, "test", 100),
            measured(CheckedCopy::Second, CheckStage::Teardown, "down", 600),
        ],
    };

    assert_eq!(timing.milliseconds_of_the_longest_copy_script(), 600);
}

#[test]
fn a_plan_written_before_the_list_of_variables_still_reads() {
    let planned_runs: PlannedRuns = serde_json::from_value(json!({
        "first_copy": "/copies/demo-check-first",
        "second_copy": "/copies/demo-check-second",
        "teardown": ["make down"],
        "limits": {"copy_script": 1_800_000, "gate_command": 900_000},
    }))
    .unwrap();

    assert_eq!(planned_runs.teardown, ["make down"]);
    assert!(planned_runs.environment_variables.is_empty());
}

#[test]
fn a_report_written_before_the_runs_in_copies_still_reads() {
    let written_earlier = r#"{"v":1,"seq":4,"time":"2026-12-27T09:00:00Z","project":"demo","type":"readiness_finished","timing":{"state":"not_checked","reason":"no_working_copies"},"repeatability":{"state":"not_checked","reason":"no_working_copies"},"isolation":{"state":"not_checked","reason":"stack_not_described"},"body":"2026-12-27/4.txt"}"#;

    let kind = serde_json::from_str::<Event>(written_earlier)
        .unwrap()
        .occurrence
        .kind;

    let no_working_copies = PointState::NotChecked {
        reason: ReasonNotChecked::NoWorkingCopies,
    };
    assert_eq!(
        kind,
        EventKind::ReadinessFinished(RunPoints {
            copies: copies_not_made(ReasonNotChecked::NoWorkingCopies),
            timing: timing_without_runs(no_working_copies),
            repeatability: repeatability_without_findings(no_working_copies),
            isolation: IsolationPoint {
                state: PointState::NotChecked {
                    reason: ReasonNotChecked::StackNotDescribed,
                },
                stack_name: None,
                setup_that_passes_only_alone: None,
            },
        })
    );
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
