#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
#[path = "../../arteld/tests/held_repository/mod.rs"]
mod held_repository;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

use artel_proto::VARIABLE_WITH_THE_NAME_OF_THE_AGENT;
use daemon_stage::{Place, git, write};
use held_repository::HeldRepository;
use serde_json::Value;
use task_console::{accept_the_changed_files, artel, arteld, printed_by};
use task_stage::{TaskStage, events_named, names_of, wait_until};

const SECRET_VALUE: &str = "correct-horse-battery-staple";

const REGISTER_WITHOUT_THE_CHECK: [&str; 5] =
    ["project", "add", "web", "web-repository", "--no-check"];
const CHECK: [&str; 3] = ["project", "check", "web"];
const LAST_REPORT: [&str; 4] = ["project", "check", "web", "--last"];
const ATTENTION: [&str; 2] = ["attention", "list"];
const DRAFT: [&str; 4] = ["project", "check", "web", "--draft"];
const STOP: [&str; 4] = ["project", "check", "web", "--stop"];

const HIDDEN_DURATION: &str = "<duration>";

const MAKEFILE: &str = "build:\n\t@true\n\ntest:\n\t@true\n\nlint:\n\t@true\n";

const POINTS_OF_THE_PREPARED_REPOSITORY: &str = "\
\tremark\tthe check does not see uncommitted files: 1
commands\tok
\tgate\tmake build\tbuild\tfrom the makefile
\tgate\tmake test\ttest\tfrom the makefile
\tgate\tmake lint\tlinter\tfrom the makefile
\tquick check\tmake lint
files outside git\tok
\tneeded\t.env\tits sample .env.example is in git
\tremark\t.env does not reach the working copy of a task: add it to `copy` or `share` of [worktree] in config.toml
\tother\tnotes.txt
\tremark\t.env looks like a secret
instructions\tok
\tfile\tCLAUDE.md
\tremark\tCLAUDE.md names `npm test`, neither the gate nor the quick check runs it
environment\tok
\tpassed\tHOME, PATH
";

const PROGRESS_OF_THE_PREPARED_REPOSITORY: &str = "\
first copy\tgate
\trunning\tmake build
\tpassed\tmake build\t<duration>
\trunning\tmake test
\tpassed\tmake test\t<duration>
\trunning\tmake lint
\tpassed\tmake lint\t<duration>
second copy\tgate
\trunning\tmake build
\tpassed\tmake build\t<duration>
\trunning\tmake test
\tpassed\tmake test\t<duration>
\trunning\tmake lint
\tpassed\tmake lint\t<duration>
";

const RUNS_OF_THE_PREPARED_REPOSITORY: &str = "\
working copies\tok
\tremark\tonly the draft brought these files, a task goes without them until config.toml names them: .env
timing\tok
\tfirst copy\tgate\tmake build\tpassed\t<duration>
\tfirst copy\tgate\tmake test\tpassed\t<duration>
\tfirst copy\tgate\tmake lint\tpassed\t<duration>
\tsecond copy\tgate\tmake build\tpassed\t<duration>
\tsecond copy\tgate\tmake test\tpassed\t<duration>
\tsecond copy\tgate\tmake lint\tpassed\t<duration>
\tlimit\tsetup or teardown of a copy\t30 min
\tlimit\ta command of the gate\t15 min
repeatability\tok
\tremark\ttwo runs of the gate showed no difference, a rare one may stay unseen
isolation\tnot checked\tconfig.toml has no `setup`, so the stack of the project is not described
";

const POINTS_OF_THE_EMPTY_REPOSITORY: &str = "\
commands\tproblem
\tproblem\tno test command is found
\tremark\tno linter command is found
files outside git\tok
instructions\tok
\tremark\tthe repository has no instructions for agents
environment\tok
\tpassed\tHOME, PATH
";

fn stage() -> TaskStage {
    TaskStage::with_one_agent(arteld(), "hold")
}

fn stage_with_a_prepared_repository() -> TaskStage {
    let stage = stage();
    let repository = stage.repository();
    stage.commit_into_repository(".gitignore", ".env\n");
    stage.commit_into_repository(".env.example", "TOKEN=\n");
    stage.commit_into_repository("Makefile", MAKEFILE);
    stage.stage.write_program("make", "exit 0");
    stage.commit_into_repository("CLAUDE.md", "Run `make test`, never `npm test`.\n");
    write(&repository.join(".env"), &format!("TOKEN={SECRET_VALUE}\n"));
    write(&repository.join("notes.txt"), "ideas\n");
    stage
}

fn checking_console(stage: &TaskStage) -> Child {
    Command::new(env!("CARGO_BIN_EXE_artel"))
        .arg("--config-dir")
        .arg(stage.stage.config_directory())
        .args(CHECK)
        .env("HOME", stage.stage.home_directory())
        .env_remove(VARIABLE_WITH_THE_NAME_OF_THE_AGENT)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn commit_line(stage: &TaskStage) -> String {
    format!(
        "commit\t{}\n",
        git(&stage.repository(), &["rev-parse", "HEAD"])
    )
}

fn with_hidden_durations(printed: &str) -> String {
    printed
        .split_inclusive(['\t', ',', '\n'])
        .map(|part| {
            let separator = part.chars().next_back().unwrap();
            let words = part.trim_end_matches(separator);
            let duration = words
                .rsplit_once(" took ")
                .map_or(words, |(_, duration)| duration);
            if is_a_measured_duration(duration) {
                let beginning = words.strip_suffix(duration).unwrap();
                format!("{beginning}{HIDDEN_DURATION}{separator}")
            } else {
                part.to_owned()
            }
        })
        .collect()
}

fn is_a_measured_duration(text: &str) -> bool {
    text.strip_suffix(" ms")
        .or_else(|| text.strip_suffix(" s"))
        .is_some_and(|number| number.parse::<f64>().is_ok())
}

fn describe_the_gate(stage: &TaskStage, commands: &[&str]) {
    stage.stage.write_into_data_directory(
        "projects/web/workflows/checked.toml",
        &format!(
            "name = \"checked\"\n\n[[step]]\nid = \"implement\"\ninstruction = \"Implement.\"\ngate = {commands:?}\n"
        ),
    );
}

fn console_waiting_for_a_long_command(stage: &TaskStage) -> Child {
    describe_the_gate(stage, &["sleep 600"]);
    printed_by(stage, &REGISTER_WITHOUT_THE_CHECK);
    let mut console = checking_console(stage);
    let mut printed_lines = BufReader::new(console.stdout.as_mut().unwrap()).lines();
    assert!(
        printed_lines.any(|line| line.unwrap() == "\trunning\tsleep 600"),
        "the console ended before the command began"
    );
    console
}

fn leave_the_journal_of_an_earlier_arteld(stage: &TaskStage) {
    stage.stage.forget_the_daemon_record();
    let journal = stage.stage.data_directory().join("projects/web/journal");
    for file in fs::read_dir(journal).unwrap() {
        let file = file.unwrap().path();
        if file.extension().unwrap() == "ledger" {
            fs::remove_file(file).unwrap();
            continue;
        }
        let without_what_came_later: String = fs::read_to_string(&file)
            .unwrap()
            .lines()
            .map(|line| {
                let mut event: Value = serde_json::from_str(line).unwrap();
                let fields = event.as_object_mut().unwrap();
                fields.remove("environment");
                fields.remove("keeps_ledger");
                fields.remove("accepted_files_sha256");
                format!("{event}\n")
            })
            .collect();
        write(&file, &without_what_came_later);
    }
}

fn readiness_events(stage: &TaskStage) -> Vec<String> {
    names_of(&stage.events())
        .into_iter()
        .filter(|name| name.starts_with("readiness_"))
        .collect()
}

#[test]
fn a_repository_without_problems_gets_its_report_and_the_code_zero() {
    let stage = stage_with_a_prepared_repository();
    printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);

    let report = printed_by(&stage, &CHECK);
    let last_report = printed_by(&stage, &LAST_REPORT);

    let quick_points = format!("{}{POINTS_OF_THE_PREPARED_REPOSITORY}", commit_line(&stage));
    assert_eq!(
        with_hidden_durations(&report),
        format!(
            "checking web\n{quick_points}{PROGRESS_OF_THE_PREPARED_REPOSITORY}\
             {RUNS_OF_THE_PREPARED_REPOSITORY}\
             draft of config.toml: artel project check web --draft\n"
        )
    );
    let (time_of_the_report, last_points) = last_report.split_once('\n').unwrap();
    assert!(
        time_of_the_report.starts_with("checked web at 20"),
        "{time_of_the_report}"
    );
    assert_eq!(
        with_hidden_durations(last_points),
        format!("{quick_points}{RUNS_OF_THE_PREPARED_REPOSITORY}")
    );
    assert_eq!(
        readiness_events(&stage),
        [
            "readiness_started",
            "readiness_points_found",
            "readiness_runs_planned",
            "readiness_stage_started",
            "readiness_stage_started",
            "readiness_finished"
        ]
    );
    assert!(!report.contains(SECRET_VALUE));
}

#[test]
fn variables_that_the_commands_lack_are_remarks_that_do_not_change_the_code() {
    let mut stage = stage_with_a_prepared_repository();
    stage.commit_into_repository("config/db.yml", "url: $DATABASE_URL\n");
    stage.write_project_config("[safety]\nenv = [\"QUEUE_URL\", \"CACHE_URL\"]\n");
    stage.stop_daemon();
    let variables = [
        ("HOME", stage.stage.home_directory().into_os_string()),
        ("PATH", stage.stage.path_with_the_programs()),
        ("CACHE_URL", OsString::from(SECRET_VALUE)),
        ("DATABASE_URL", OsString::from(SECRET_VALUE)),
        ("HTTPS_PROXY", OsString::from(SECRET_VALUE)),
        ("SSH_AUTH_SOCK", OsString::from(SECRET_VALUE)),
    ];
    stage.start_daemon_again_with_only(&variables);
    printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);

    let report = printed_by(&stage, &CHECK);

    assert!(
        report.contains(
            "\nenvironment\tok
\tpassed\tCACHE_URL, HOME, PATH
\tremark\tQUEUE_URL is named in `env` of [safety], but it is not set in arteld
\tremark\tconfig/db.yml mentions DATABASE_URL, which is set in arteld but not passed to commands: \
             name it in `env` of [safety] in config.toml
\tremark\tset in arteld but not passed to commands: HTTPS_PROXY, SSH_AUTH_SOCK. \
             A program that needs such a variable often fails without naming it: \
             name it in `env` of [safety] in config.toml
first copy\t"
        ),
        "{report}"
    );
    assert!(!report.contains(SECRET_VALUE));
}

#[test]
fn a_report_made_before_the_environment_was_looked_at_is_still_shown() {
    let mut stage = stage_with_a_prepared_repository();
    printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);
    printed_by(&stage, &CHECK);
    stage.stop_daemon();
    leave_the_journal_of_an_earlier_arteld(&stage);
    stage.start_daemon_again();

    let last_report = printed_by(&stage, &LAST_REPORT);
    let questions = printed_by(&stage, &ATTENTION);
    accept_the_changed_files(&stage);
    let questions_after_the_answer = printed_by(&stage, &ATTENTION);

    assert!(
        questions
            .contains("\tunaccepted_files\tarteld has no record of the settings you accepted, "),
        "{questions}"
    );
    assert!(!questions.contains("\toption revert\t"), "{questions}");
    assert!(
        !questions_after_the_answer.contains("\tunaccepted_files\t"),
        "{questions_after_the_answer}"
    );
    assert!(!names_of(&stage.events()).contains(&"foreign_lines_found".to_owned()));
    assert!(
        last_report.contains(
            "\nenvironment\tnot checked\tthe report is older than this point, a new check fills it in\n"
        ),
        "{last_report}"
    );
}

#[test]
fn an_installation_that_only_the_draft_brought_is_named_until_the_config_names_it() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage();
    stage.commit_into_repository("package.json", "{\"scripts\": {\"test\": \"vitest\"}}\n");
    stage.commit_into_repository("package-lock.json", "{}\n");
    stage.stage.write_program("npm", "exit 0");
    printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);

    let report_without_a_config = printed_by(&stage, &CHECK);
    stage.write_project_config(&printed_by(&stage, &DRAFT));
    let report_with_the_draft_as_the_config = printed_by(&stage, &CHECK);

    assert!(
        report_without_a_config.contains(
            "working copies\tok\n\tremark\tonly the draft brought this setup, \
             a task goes without it until config.toml names it: npm ci\ntiming\t"
        ),
        "{report_without_a_config}"
    );
    assert!(
        report_with_the_draft_as_the_config.contains("working copies\tok\ntiming\t"),
        "{report_with_the_draft_as_the_config}"
    );
}

#[test]
fn a_problem_gives_the_code_three_to_the_check_and_to_its_last_report() {
    let stage = stage();
    printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);

    let check = artel(&stage, &CHECK);
    let last_report = artel(&stage, &LAST_REPORT);
    let draft = artel(&stage, &DRAFT);

    for printed in [&check, &last_report] {
        assert_eq!(printed.exit_code, Some(3), "{}", printed.errors);
        assert_eq!(printed.errors, "");
        assert!(
            printed.output.contains(POINTS_OF_THE_EMPTY_REPOSITORY),
            "{}",
            printed.output
        );
    }
    assert_eq!(draft.exit_code, Some(0));
}

#[test]
fn the_draft_is_printed_as_it_is_so_that_it_can_become_the_config() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage_with_a_prepared_repository();
    printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);
    printed_by(&stage, &CHECK);

    let draft = printed_by(&stage, &DRAFT);
    stage.write_project_config(&draft);
    let check_with_the_draft_as_the_config = printed_by(&stage, &CHECK);
    let draft_from_the_draft = printed_by(&stage, &DRAFT);

    assert_eq!(
        draft,
        "\
# Draft of config.toml, made by `artel project check`.
# A setting stays a comment until the check has seen it work in a working copy.

[worktree]
# Proposed by `artel project check`:
copy = [\".env\"]

[gate]
# Proposed by `artel project check`:
quick = [\"make lint\"]
# Not turned on, a change of these files would wait for your answer:
# protect = [\"Makefile\"]

# The gate belongs to a step of a workflow template and not to this file:
# gate = [\"make build\", \"make test\", \"make lint\"]

# Files that look like secrets, Artel does not read `secret` of this section yet:
# [safety]
# secret = [\".env\"]
"
    );
    assert!(check_with_the_draft_as_the_config.contains("commands\tok\n"));
    assert!(
        !check_with_the_draft_as_the_config.contains("only the draft brought"),
        "{check_with_the_draft_as_the_config}"
    );
    assert_eq!(draft_from_the_draft, draft);
    assert!(!draft.contains(SECRET_VALUE));
}

#[test]
fn without_a_report_the_code_is_one_and_the_reason_is_named() {
    let stage = stage();
    printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);

    let last_report = artel(&stage, &LAST_REPORT);
    let draft = artel(&stage, &DRAFT);
    let unknown_project = artel(&stage, &["project", "check", "ghost"]);
    stage.write_project_config("[worktree]\nbase = \"no-such-branch\"\n");
    let failed_check = artel(&stage, &CHECK);

    for printed in [last_report, draft] {
        assert_eq!(printed.exit_code, Some(1));
        assert_eq!(printed.output, "");
        assert_eq!(
            printed.errors,
            "artel: arteld refused: project `web` has no readiness report yet: run `artel project check web`\n"
        );
    }
    assert_eq!(unknown_project.exit_code, Some(1));
    assert_eq!(
        unknown_project.errors,
        "artel: arteld refused: project `ghost` is not registered\n"
    );
    assert_eq!(failed_check.exit_code, Some(1));
    assert_eq!(failed_check.output, "checking web\n");
    assert!(
        failed_check
            .errors
            .starts_with("artel: the readiness check of `web` gave no report: ")
            && failed_check.errors.contains("no-such-branch"),
        "{}",
        failed_check.errors
    );
}

#[test]
fn a_red_command_a_fired_limit_and_a_failed_teardown_are_named_where_they_happened() {
    let stage = stage();
    describe_the_gate(&stage, &["exit 4", "sleep 600"]);
    stage.write_project_config(
        "[worktree]\nsetup = [\"true\"]\nteardown = [\"exit 5\"]\ntimeout = \"90s\"\n\n[gate]\ntimeout = \"1s\"\ncount = \"echo many\"\n",
    );
    printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);

    let check = artel(&stage, &CHECK);

    assert_eq!(check.exit_code, Some(3), "{}", check.errors);
    let printed = with_hidden_durations(&check.output);
    let runs = &printed[printed.find("first copy\tsetup\n").unwrap()..];
    assert_eq!(
        runs,
        "\
first copy\tsetup
\trunning\ttrue
\tpassed\ttrue\t<duration>
first copy\tgate
\trunning\texit 4
\tfailed, exit code 4\texit 4\t<duration>
\trunning\tsleep 600
\tstopped at its time limit\tsleep 600\t<duration>
first copy\ttest count
\trunning\techo many
\tpassed\techo many\t<duration>
second copy\tsetup
\trunning\ttrue
\tpassed\ttrue\t<duration>
first copy\tteardown
\trunning\texit 5
\tfailed, exit code 5\texit 5\t<duration>
second copy\tgate
\trunning\texit 4
\tfailed, exit code 4\texit 4\t<duration>
\trunning\tsleep 600
\tstopped at its time limit\tsleep 600\t<duration>
second copy\tteardown
\trunning\texit 5
\tfailed, exit code 5\texit 5\t<duration>
working copies\tproblem
\tproblem\tteardown of the first copy failed: exit 5
\tproblem\tteardown of the second copy failed: exit 5
timing\tproblem
\tfirst copy\tsetup\ttrue\tpassed\t<duration>
\tfirst copy\tgate\texit 4\tfailed, exit code 4\t<duration>
\tfirst copy\tgate\tsleep 600\tstopped at its time limit\t<duration>
\tfirst copy\ttest count\techo many\tpassed, but printed no number\t<duration>
\tsecond copy\tsetup\ttrue\tpassed\t<duration>
\tfirst copy\tteardown\texit 5\tfailed, exit code 5\t<duration>
\tsecond copy\tgate\texit 4\tfailed, exit code 4\t<duration>
\tsecond copy\tgate\tsleep 600\tstopped at its time limit\t<duration>
\tsecond copy\tteardown\texit 5\tfailed, exit code 5\t<duration>
\tlimit\tsetup or teardown of a copy\t1 min 30 s
\tlimit\ta command of the gate\t<duration>
\tremark\ta command of the gate took <duration>, more than half of its limit
repeatability\tproblem
\tproblem\t`exit 4` is red in both copies
\tno output\tboth copies
\tproblem\t`sleep 600` is red in both copies
\tno output\tboth copies
isolation\tok
draft of config.toml: artel project check web --draft
"
    );
}

#[test]
fn an_unstable_gate_is_told_from_a_red_one_by_its_commands_and_tests() {
    let stage = stage();
    let name_of_the_copy = "${PWD##*-check-}";
    let red_libtest = "test result: FAILED. 0 passed; 1 failed;";
    let red_in_the_first = format!(
        "[ {name_of_the_copy} = second ] || {{ printf 'failures:\\n    adds\\n\\n{red_libtest}\\n'; exit 1; }}"
    );
    let red_with_different_tests = format!(
        "printf 'failures:\\n    always\\n    in_%s\\n\\n{red_libtest}\\n' {name_of_the_copy}; exit 1"
    );
    let red_without_tests = "echo looking; echo wrong; exit 1";
    let red_in_the_second_without_tests =
        format!("echo {name_of_the_copy}; [ {name_of_the_copy} = first ]");
    describe_the_gate(
        &stage,
        &[
            &red_in_the_first,
            &red_with_different_tests,
            red_without_tests,
            &red_in_the_second_without_tests,
        ],
    );
    printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);

    let check = artel(&stage, &CHECK);

    assert_eq!(check.exit_code, Some(3), "{}", check.errors);
    let repeatability = &check.output
        [check.output.find("repeatability\t").unwrap()..check.output.find("isolation\t").unwrap()];
    assert_eq!(
        repeatability,
        format!(
            "\
repeatability\tproblem
\tproblem\t`{red_in_the_first}` is unstable: red in the first copy, green in the second copy
\tfailed test\tfirst copy\tadds
\tproblem\t`{red_with_different_tests}` is red in both copies, but not with the same tests
\tfailed test\tboth copies\talways
\tfailed test\tfirst copy\tin_first
\tfailed test\tsecond copy\tin_second
\tremark\ta run that stops at a failed test does not reach the rest, so a test named for one copy may fail every time
\tproblem\t`{red_without_tests}` is red in both copies
\tend of the output\tboth copies
\t\tlooking
\t\twrong
\tproblem\t`{red_in_the_second_without_tests}` is unstable: green in the first copy, red in the second copy
\tend of the output\tfirst copy
\t\tfirst
\tend of the output\tsecond copy
\t\tsecond
"
        )
    );
}

#[test]
fn a_conflict_of_two_copies_is_told_from_a_setup_that_cannot_be_repeated() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage();
    let passes_only_alone = "[ ! -e ../web-check-first ] || [ ${PWD##*-check-} = first ]";
    let passes_only_once = "[ ${PWD##*-check-} = first ]";
    describe_the_gate(&stage, &["true"]);
    printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);

    stage.write_project_config(&format!("[worktree]\nsetup = [\"{passes_only_alone}\"]\n"));
    let conflict = artel(&stage, &CHECK);
    stage.write_project_config(&format!("[worktree]\nsetup = [\"{passes_only_once}\"]\n"));
    let not_repeatable = artel(&stage, &CHECK);

    for check in [&conflict, &not_repeatable] {
        assert_eq!(check.exit_code, Some(3), "{}", check.errors);
        assert!(
            check
                .output
                .contains("\nsecond copy\tsetup without the first copy\n"),
            "{}",
            check.output
        );
    }
    for expected in [
        "working copies\tok\n".to_owned(),
        format!(
            "isolation\tproblem\n\tproblem\tsetup of the second copy failed beside the first copy and passed without it: {passes_only_alone}\n"
        ),
    ] {
        assert!(conflict.output.contains(&expected), "{}", conflict.output);
    }
    for expected in [
        format!(
            "working copies\tproblem\n\tproblem\tsetup passed in the first copy, but failed in the second copy even without the first one: {passes_only_once}\n"
        ),
        "repeatability\tnot checked\tsetup of a working copy failed\n".to_owned(),
        "isolation\tnot checked\tsetup of a working copy failed\n".to_owned(),
    ] {
        assert!(
            not_repeatable.output.contains(&expected),
            "{}",
            not_repeatable.output
        );
    }
}

#[test]
fn the_printed_durations_are_the_measured_ones() {
    let stage = stage();
    describe_the_gate(&stage, &["sleep 0.2", "sleep 1.2"]);
    stage.write_project_config("[gate]\ncount = \"echo 7\"\n");
    printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);

    let report = artel(&stage, &CHECK).output;

    let measured: Vec<u64> = events_named(&stage.events(), "check_command_finished")
        .into_iter()
        .map(|event| event.occurrence.duration_milliseconds.unwrap())
        .collect();
    let [short, long, count, ..] = measured[..] else {
        panic!("not all commands ran: {measured:?}");
    };
    for expected_line in [
        format!("\tpassed\tsleep 0.2\t{short} ms\n"),
        format!(
            "\tpassed\tsleep 1.2\t{}.{} s\n",
            long / 1_000,
            long % 1_000 / 100
        ),
        format!("\tpassed, 7 tests\techo 7\t{count} ms\n"),
        format!("\tfirst copy\ttest count\techo 7\tpassed, 7 tests\t{count} ms\n"),
    ] {
        assert!(report.contains(&expected_line), "{expected_line}{report}");
    }
    assert!(!report.contains("more than half"));
}

#[test]
fn a_stop_ends_the_check_and_the_console_that_follows_it() {
    let stage = stage();
    let following_console = console_waiting_for_a_long_command(&stage);

    let stopped = artel(&stage, &STOP);
    let followed = following_console.wait_with_output().unwrap();
    let nothing_to_stop = artel(&stage, &STOP);

    assert_eq!(stopped.exit_code, Some(0), "{}", stopped.errors);
    assert_eq!(
        stopped.output,
        "stopping the check of web\nthe check of web is stopped, its working copies are removed\n"
    );
    assert_eq!(followed.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(followed.stderr).unwrap(),
        "artel: the readiness check of `web` gave no report: it was stopped\n"
    );
    assert_eq!(nothing_to_stop.exit_code, Some(1));
    assert_eq!(
        nothing_to_stop.errors,
        "artel: arteld refused: no readiness check of project `web` runs now\n"
    );
}

#[test]
fn a_stop_that_could_not_tear_a_copy_down_gives_the_code_three() {
    let stage = stage();
    stage.write_project_config("[worktree]\nteardown = [\"exit 5\"]\n");
    let following_console = console_waiting_for_a_long_command(&stage);

    let stopped = artel(&stage, &STOP);
    let followed = following_console.wait_with_output().unwrap();

    let problem = "\tproblem\tteardown of the first copy failed: exit 5\n";
    assert_eq!(stopped.exit_code, Some(3), "{}", stopped.errors);
    assert_eq!(
        stopped.output,
        format!("stopping the check of web\nthe check of web is stopped\n{problem}")
    );
    assert_eq!(followed.status.code(), Some(1));
    assert!(
        String::from_utf8(followed.stdout)
            .unwrap()
            .ends_with(problem)
    );
}

#[test]
fn the_last_report_the_draft_and_the_stop_are_not_asked_for_together() {
    let stage = stage();

    for (one, another) in [
        ("--last", "--draft"),
        ("--last", "--stop"),
        ("--draft", "--stop"),
    ] {
        let printed = artel(&stage, &["project", "check", "web", one, another]);

        assert_eq!(printed.exit_code, Some(2));
        assert!(
            printed.errors.contains(one) && printed.errors.contains(another),
            "{}",
            printed.errors
        );
    }
}

#[test]
fn a_registration_shows_the_quick_points_and_succeeds_even_with_a_problem() {
    let stage = stage();

    let registered = printed_by(&stage, &["project", "add", "web", "web-repository"]);

    assert_eq!(
        registered,
        format!(
            "registered web at {}\n{}{POINTS_OF_THE_EMPTY_REPOSITORY}\
             the check ran no commands, its report: artel project check web --last\n",
            stage.repository().display(),
            commit_line(&stage)
        )
    );
    wait_until("the end of the check", || {
        readiness_events(&stage).contains(&"readiness_finished".to_owned())
    });
    assert_eq!(artel(&stage, &LAST_REPORT).exit_code, Some(3));
}

#[test]
fn a_registration_names_the_commands_that_run_in_both_copies_and_how_to_stop_them() {
    let stage = stage();
    describe_the_gate(&stage, &["true", "sleep 600"]);
    stage.write_project_config("[worktree]\nsetup = [\"echo ready\"]\n");

    let registered = printed_by(&stage, &["project", "add", "web", "web-repository"]);
    let stopped = printed_by(&stage, &STOP);

    assert!(
        registered.ends_with(
            "\
the check goes on in arteld and runs these commands in each of two new working copies:
\tsetup\techo ready
\tgate\ttrue
\tgate\tsleep 600
its report: artel project check web --last
to stop it: artel project check web --stop
"
        ),
        "{registered}"
    );
    assert_eq!(
        stopped,
        "stopping the check of web\nthe check of web is stopped, its working copies are removed\n"
    );
}

#[test]
fn an_installation_that_the_config_leaves_out_is_not_named_among_the_commands_that_run() {
    let stage = stage();
    stage.commit_into_repository("package.json", "{\"scripts\": {\"test\": \"vitest\"}}\n");
    stage.commit_into_repository("package-lock.json", "{}\n");
    stage.stage.write_program("npm", "exit 0");
    stage.write_project_config("[gate]\ntimeout = \"1m\"\n");

    let registered = printed_by(&stage, &["project", "add", "web", "web-repository"]);

    assert!(
        registered.contains("in each of two new working copies:\n\tgate\tnpm "),
        "{registered}"
    );
}

#[test]
fn a_registration_without_the_check_writes_no_event_of_it() {
    let stage = stage();

    let registered = printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);
    printed_by(&stage, &["project", "list"]);

    assert_eq!(
        registered,
        format!("registered web at {}\n", stage.repository().display())
    );
    assert_eq!(
        names_of(&stage.events()),
        ["project_registered", "settings_changed"]
    );
}

#[test]
fn a_refused_check_does_not_undo_the_registration() {
    let stage = stage();
    stage.write_project_config("[worktree]\nsetup = \"npm ci\"\n");

    let registered = artel(&stage, &["project", "add", "web", "web-repository"]);
    let listed = printed_by(&stage, &["project", "list"]);

    assert_eq!(registered.exit_code, Some(0));
    assert_eq!(
        registered.output,
        format!("registered web at {}\n", stage.repository().display())
    );
    assert!(
        registered.errors.starts_with(
            "artel: the project is registered, but its readiness is not known: arteld refused: "
        ) && registered.errors.contains("setup"),
        "{}",
        registered.errors
    );
    assert_eq!(listed, format!("web\t{}\n", stage.repository().display()));
}

#[test]
fn an_interrupted_console_ends_only_its_own_output_and_the_next_one_joins_the_check() {
    let stage = stage();
    let held = HeldRepository::of(&stage);
    printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);
    let mut interrupted_console = checking_console(&stage);
    held.wait_until_reached();
    let interrupted = Command::new("kill")
        .args(["-INT", &interrupted_console.id().to_string()])
        .status()
        .unwrap();
    assert!(interrupted.success());
    let status_of_the_interrupted_console = interrupted_console.wait().unwrap();

    let mut joined_console = checking_console(&stage);
    let mut printed_lines = BufReader::new(joined_console.stdout.take().unwrap()).lines();
    let first_line = printed_lines.next().unwrap().unwrap();
    held.release();
    let last_line = printed_lines.last().unwrap().unwrap();
    let status_of_the_joined_console = joined_console.wait().unwrap();

    assert_eq!(status_of_the_interrupted_console.code(), None);
    assert_eq!(first_line, "joined the check of web that already runs");
    assert_eq!(
        last_line,
        "draft of config.toml: artel project check web --draft"
    );
    assert_eq!(status_of_the_joined_console.code(), Some(3));
    assert_eq!(
        readiness_events(&stage),
        [
            "readiness_started",
            "readiness_points_found",
            "readiness_finished"
        ]
    );
}
