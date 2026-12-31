#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
#[path = "../../arteld/tests/repository_traces/mod.rs"]
mod repository_traces;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use artel_proto::EventKind;
use daemon_stage::{Place, git, write};
use repository_traces::RepositoryTraces;
use task_console::{artel, arteld, printed_by};
use task_stage::{TaskStage, wait_until};

const REGISTER: [&str; 4] = ["project", "add", "web", "web-repository"];
const CHECK: [&str; 3] = ["project", "check", "web"];
const LAST_REPORT: [&str; 4] = ["project", "check", "web", "--last"];
const DRAFT: [&str; 4] = ["project", "check", "web", "--draft"];

const SECRET_VALUE: &str = "correct-horse-battery-staple";

const MAKEFILE: &str = "\
build:
\t@sh scripts/build.sh

test:
\t@sh scripts/test.sh

lint:
\t@sh scripts/lint.sh
";

const MAKE_THAT_RUNS_THE_SCRIPT_OF_THE_TARGET: &str = "exec sh \"scripts/$1.sh\"";

const BUILD_THAT_NEEDS_THE_FILE_OUTSIDE_GIT: &str = "grep -q TOKEN .env\n";

const TESTS_THAT_LEAVE_THEIR_CART_BEHIND: &str = r#"mkdir -p "$HOME"
echo "test cart::is_empty ... ok"
if mkdir "$HOME/cart"; then
    echo "test cart::adds ... ok"
else
    printf 'failures:\n    cart::adds\n\ntest result: FAILED. 1 passed; 1 failed;\n'
    exit 101
fi
"#;

const POINTS_SHOWN_AT_THE_REGISTRATION: &str = "\
commands\tok
\tgate\tmake build\tbuild\tfrom the makefile
\tgate\tmake test\ttest\tfrom the makefile
\tgate\tmake lint\tlinter\tfrom the makefile
\tquick check\tmake lint
files outside git\tok
\tneeded\t.env\tits sample .env.example is in git
\tremark\t.env does not reach the working copy of a task: add it to `copy` or `share` of [worktree] in config.toml
\tremark\t.env looks like a secret
instructions\tok
\tfile\tCLAUDE.md
\tremark\tCLAUDE.md does not reach the working copy of a task: add it to `copy` or `share` of [worktree] in config.toml
environment\tok
\tpassed\tHOME, PATH
";

const UNSTABLE_TEST: &str = "\
repeatability\tproblem
\tproblem\t`make test` is unstable: green in the first copy, red in the second copy
\tfailed test\tsecond copy\tcart::adds
isolation\t";

const DRAFT_WITH_WHAT_WORKED: &str = "\
# Draft of config.toml, made by `artel project check`.
# A setting stays a comment until the check has seen it work in a working copy.

[worktree]
# Proposed by `artel project check`:
copy = [\".env\", \"CLAUDE.md\"]

[gate]
# Proposed by `artel project check`:
quick = [\"make lint\"]
# Not turned on, a change of these files would wait for your answer:
# protect = [\"Makefile\"]

# The gate belongs to a step of a workflow template and not to this file:
# Keep in mind, `make test` failed in the second copy.
# gate = [\"make build\", \"make test\", \"make lint\"]

# Files that look like secrets, Artel does not read `secret` of this section yet:
# [safety]
# secret = [\".env\"]
";

const STACK_IS_NOT_DESCRIBED: &str = "isolation\tnot checked\tconfig.toml has no `setup`, so the stack of the project is not described";

fn tests_that_clean_their_cart() -> String {
    let remove_the_cart = "rmdir \"$HOME/cart\"\n";
    format!(
        "if [ -d \"$HOME/cart\" ]; then {remove_the_cart}fi\n{TESTS_THAT_LEAVE_THEIR_CART_BEHIND}{remove_the_cart}"
    )
}

fn stage_with_an_unstable_test() -> TaskStage {
    let stage = TaskStage::with_one_agent(arteld(), "hold");
    stage
        .stage
        .write_program("make", MAKE_THAT_RUNS_THE_SCRIPT_OF_THE_TARGET);
    stage.commit_into_repository(".gitignore", ".env\nCLAUDE.md\n");
    stage.commit_into_repository(".env.example", "TOKEN=\n");
    stage.commit_into_repository("scripts/build.sh", BUILD_THAT_NEEDS_THE_FILE_OUTSIDE_GIT);
    stage.commit_into_repository("scripts/lint.sh", "exit 0\n");
    stage.commit_into_repository("scripts/test.sh", TESTS_THAT_LEAVE_THEIR_CART_BEHIND);
    stage.commit_into_repository("Makefile", MAKEFILE);
    let repository = stage.repository();
    write(&repository.join(".env"), &format!("TOKEN={SECRET_VALUE}\n"));
    write(
        &repository.join("CLAUDE.md"),
        "Run `make test` before you finish.\n",
    );
    stage
}

fn wait_for_the_end_of_the_check(stage: &TaskStage) {
    wait_until("the end of the check", || {
        stage
            .events()
            .iter()
            .any(|event| matches!(event.occurrence.kind, EventKind::ReadinessFinished(_)))
    });
}

fn lines_with_the_states_of_points(report: &str) -> Vec<&str> {
    report
        .lines()
        .filter(|line| !line.starts_with('\t') && !line.starts_with("check"))
        .collect()
}

fn commit_of_the_repository(stage: &TaskStage) -> String {
    git(&stage.repository(), &["rev-parse", "HEAD"])
}

#[test]
fn a_new_project_is_led_from_its_registration_through_an_unstable_test_to_a_check_without_problems()
{
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage_with_an_unstable_test();
    let repository = stage.repository();
    let traces_before_the_registration = RepositoryTraces::of(&repository);

    let registration = printed_by(&stage, &REGISTER);
    wait_for_the_end_of_the_check(&stage);
    let report_with_the_problem = artel(&stage, &LAST_REPORT);
    let draft = printed_by(&stage, &DRAFT);

    assert_eq!(
        registration,
        format!(
            "registered web at {}\ncommit\t{}\n{POINTS_SHOWN_AT_THE_REGISTRATION}\
             the check goes on in arteld and runs these commands in each of two new working copies:\n\
             \tgate\tmake build\n\tgate\tmake test\n\tgate\tmake lint\n\
             its report: artel project check web --last\n\
             to stop it: artel project check web --stop\n",
            repository.display(),
            commit_of_the_repository(&stage)
        )
    );
    assert_eq!(report_with_the_problem.exit_code, Some(3));
    assert!(
        report_with_the_problem.output.contains(UNSTABLE_TEST),
        "{}",
        report_with_the_problem.output
    );
    assert_eq!(draft, DRAFT_WITH_WHAT_WORKED);
    assert_eq!(
        RepositoryTraces::of(&repository),
        traces_before_the_registration
    );

    stage.commit_into_repository("scripts/test.sh", &tests_that_clean_their_cart());
    stage.write_project_config(&draft);
    let traces_before_the_second_check = RepositoryTraces::of(&repository);

    let second_check = printed_by(&stage, &CHECK);
    let second_report = printed_by(&stage, &LAST_REPORT);

    assert_eq!(
        lines_with_the_states_of_points(&second_report),
        [
            &format!("commit\t{}", commit_of_the_repository(&stage)),
            "commands\tok",
            "files outside git\tok",
            "instructions\tok",
            "environment\tok",
            "working copies\tok",
            "timing\tok",
            "repeatability\tok",
            STACK_IS_NOT_DESCRIBED,
        ]
    );
    assert!(
        !second_report.contains("does not reach the working copy of a task"),
        "{second_report}"
    );
    assert_eq!(
        RepositoryTraces::of(&repository),
        traces_before_the_second_check
    );
    for printed in [
        &registration,
        &report_with_the_problem.output,
        &draft,
        &second_check,
        &second_report,
    ] {
        assert!(!printed.contains(SECRET_VALUE), "{printed}");
    }
}
