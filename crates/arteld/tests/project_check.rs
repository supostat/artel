mod daemon_stage;
mod held_repository;
mod task_client;
mod task_stage;

use std::ffi::OsString;
use std::fs;
use std::process::Command;

use artel_proto::{
    CommandKind, CommandSource, EnvironmentPoint, Event, EventKind, FixedStackName,
    MentionedVariable, NeedOfAFile, NeededFile, OperatorClient, PointState, ReadinessCancellation,
    ReasonNotChecked, StackNamePlace,
};
use daemon_stage::{Place, git, write};
use held_repository::HeldRepository;
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, refusal_of, soon,
};
use task_stage::{PROJECT, TaskStage, events_named, names_of, wait_until};

const SECRET_VALUE: &str = "correct-horse-battery-staple";

const MAKEFILE: &str = "build:\n\tcc main.c\n\ntest:\n\t./run-tests\n\nlint:\n\t./run-linter\n";

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["true"]
"#;

fn stage() -> TaskStage {
    TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "hold")
}

fn readiness_events(stage: &TaskStage) -> Vec<Event> {
    stage
        .events()
        .into_iter()
        .filter(|event| names_of(std::slice::from_ref(event))[0].starts_with("readiness_"))
        .collect()
}

fn wait_for(stage: &TaskStage, count: usize, kind_name: &str) {
    wait_until(&format!("event `{kind_name}` number {count}"), || {
        events_named(&stage.events(), kind_name).len() >= count
    });
}

async fn finished_check(stage: &TaskStage, client: &mut OperatorClient) {
    let finished_earlier = events_named(&stage.events(), "readiness_finished").len();
    soon(client.check_project(PROJECT)).await.unwrap();
    wait_for(stage, finished_earlier + 1, "readiness_finished");
}

fn cancellations(stage: &TaskStage) -> Vec<ReadinessCancellation> {
    stage
        .events()
        .into_iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::ReadinessCancelled { reason, .. } => Some(reason),
            _ => None,
        })
        .collect()
}

fn not_checked(reason: ReasonNotChecked) -> PointState {
    PointState::NotChecked { reason }
}

#[tokio::test]
async fn the_quick_points_of_a_repository_on_the_disk_are_found_and_a_draft_is_made() {
    let stage = stage();
    let repository = stage.repository();
    stage.commit_into_repository(".gitignore", ".env\nnotes/\nserver.key\nCLAUDE.md\n");
    stage.commit_into_repository(".env.example", "TOKEN=\n");
    stage.commit_into_repository("README.md", "Agents read CLAUDE.md.\n");
    stage.commit_into_repository("Makefile", MAKEFILE);
    write(&repository.join(".env"), &format!("TOKEN={SECRET_VALUE}\n"));
    write(&repository.join("server.key"), SECRET_VALUE);
    write(&repository.join("notes/ideas.txt"), "ideas\n");
    write(
        &repository.join("CLAUDE.md"),
        "Run `make test` or `npm test`.\n",
    );
    let mut client = client_with_the_project(&stage).await;

    finished_check(&stage, &mut client).await;
    let report = soon(client.project_readiness(PROJECT)).await.unwrap();

    assert_eq!(
        report.quick.commit,
        git(&repository, &["rev-parse", "HEAD"])
    );
    let commands = &report.quick.commands;
    assert_eq!(commands.state, PointState::Ok);
    assert_eq!(
        commands
            .gate
            .iter()
            .map(|found| (found.command.as_str(), found.kinds.as_slice(), found.source))
            .collect::<Vec<_>>(),
        [
            (
                "make build",
                [CommandKind::Build].as_slice(),
                CommandSource::Makefile
            ),
            (
                "make test",
                [CommandKind::Tests].as_slice(),
                CommandSource::Makefile
            ),
            (
                "make lint",
                [CommandKind::Linter].as_slice(),
                CommandSource::Makefile
            ),
        ]
    );
    let files_outside_git = &report.quick.files_outside_git;
    assert_eq!(
        files_outside_git.needed,
        [NeededFile {
            path: ".env".to_owned(),
            need: NeedOfAFile::SampleInGit {
                sample: ".env.example".to_owned()
            },
        }]
    );
    assert_eq!(files_outside_git.left_out_of_the_copy, [".env"]);
    assert_eq!(files_outside_git.others, ["notes/", "server.key"]);
    assert_eq!(files_outside_git.secrets, [".env", "server.key"]);
    let instructions = &report.quick.instructions;
    assert_eq!(instructions.files, ["CLAUDE.md"]);
    assert_eq!(instructions.left_out_of_the_copy, ["CLAUDE.md"]);
    assert_eq!(
        instructions
            .differences
            .iter()
            .map(|difference| difference.command.as_str())
            .collect::<Vec<_>>(),
        ["npm test"]
    );
    assert!(
        report
            .draft
            .contains("\ncopy = [\".env\", \"CLAUDE.md\"]\n"),
        "{}",
        report.draft
    );
    assert!(!report.quick.have_a_problem());
}

#[tokio::test]
async fn without_commands_there_is_no_gate_to_measure_and_only_a_described_setup_is_tried() {
    let stage = stage();
    let mut client = client_with_the_project(&stage).await;

    finished_check(&stage, &mut client).await;
    let nothing_to_run = soon(client.project_readiness(PROJECT)).await.unwrap();
    stage.write_project_config("[worktree]\nsetup = [\"true\"]\n");
    finished_check(&stage, &mut client).await;
    let only_a_setup = soon(client.project_readiness(PROJECT)).await.unwrap();

    assert_eq!(nothing_to_run.quick.commands.state, PointState::Problem);
    assert_eq!(
        nothing_to_run.quick.commands.missing,
        [CommandKind::Tests, CommandKind::Linter]
    );
    let no_commands = not_checked(ReasonNotChecked::NoCommands);
    assert_eq!(nothing_to_run.runs.copies.state, no_commands);
    assert_eq!(
        nothing_to_run.runs.isolation.state,
        not_checked(ReasonNotChecked::StackNotDescribed)
    );
    assert!(nothing_to_run.runs.timing.commands.is_empty());
    assert_eq!(nothing_to_run.runs.timing.limits, None);
    assert_eq!(only_a_setup.runs.copies.state, PointState::Ok);
    assert_eq!(only_a_setup.runs.isolation.state, PointState::Ok);
    assert_eq!(only_a_setup.runs.timing.commands.len(), 2);
    for runs in [&nothing_to_run.runs, &only_a_setup.runs] {
        assert_eq!(runs.timing.state, no_commands);
        assert_eq!(runs.repeatability.state, no_commands);
    }
}

#[tokio::test]
async fn the_settings_of_the_human_decide_what_reaches_a_copy_and_what_the_quick_check_is() {
    let stage = stage();
    let repository = stage.repository();
    stage.commit_into_repository(".gitignore", ".env\nCLAUDE.md\n");
    stage.commit_into_repository(".env.example", "TOKEN=\n");
    write(&repository.join(".env"), "TOKEN=1\n");
    write(&repository.join("CLAUDE.md"), "Run `npm test`.\n");
    stage.write_project_config(
        "# mine\n[worktree]\nsetup = [\"make prepare\"]\ncopy = [\".env\"]\nshare = [\"CLAUDE.md\"]\n\n[gate]\nquick = [\"npm test\"]\n",
    );
    let mut client = client_with_the_project(&stage).await;

    finished_check(&stage, &mut client).await;
    let report = soon(client.project_readiness(PROJECT)).await.unwrap();

    assert_eq!(report.quick.commands.quick, ["npm test"]);
    assert_eq!(report.quick.commands.setup, ["make prepare"]);
    assert_eq!(report.quick.files_outside_git.needed.len(), 1);
    assert!(
        report
            .quick
            .files_outside_git
            .left_out_of_the_copy
            .is_empty()
    );
    assert!(report.quick.instructions.left_out_of_the_copy.is_empty());
    assert!(report.quick.instructions.differences.is_empty());
    assert!(report.draft.starts_with("# mine\n"), "{}", report.draft);
}

#[tokio::test]
async fn a_fixed_stack_name_is_a_problem_only_when_a_teardown_would_reach_the_main_stack() {
    let stage = stage();
    let repository = stage.repository();
    stage.commit_into_repository(".gitignore", ".env\n");
    stage.commit_into_repository("compose.yaml", "services: {}\n");
    write(
        &repository.join(".env"),
        &format!("COMPOSE_PROJECT_NAME=shop\nTOKEN={SECRET_VALUE}\n"),
    );
    stage.write_project_config("[worktree]\nteardown = [\"docker compose down\"]\n");
    let mut client = client_with_the_project(&stage).await;

    finished_check(&stage, &mut client).await;
    let env_file_stays_outside = soon(client.project_readiness(PROJECT)).await.unwrap();
    stage.write_project_config(
        "[worktree]\nteardown = [\"docker compose down\"]\ncopy = [\".env\"]\n",
    );
    finished_check(&stage, &mut client).await;
    let env_file_is_copied = soon(client.project_readiness(PROJECT)).await.unwrap();
    stage.write_project_config("[worktree]\ncopy = [\".env\"]\n");
    finished_check(&stage, &mut client).await;
    let nothing_is_torn_down = soon(client.project_readiness(PROJECT)).await.unwrap();

    for report in [&env_file_stays_outside, &nothing_is_torn_down] {
        assert_eq!(report.runs.isolation.stack_name, None);
        assert!(!report.runs.have_a_problem());
    }
    assert_eq!(env_file_is_copied.runs.isolation.state, PointState::Problem);
    assert_eq!(
        env_file_is_copied.runs.isolation.stack_name,
        Some(FixedStackName {
            name: "shop".to_owned(),
            place: StackNamePlace::EnvFile,
        })
    );
}

#[tokio::test]
async fn a_stack_name_of_the_daemon_counts_only_when_the_commands_get_it() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let mut stage = stage();
    stage.stop_daemon();
    let variables = [
        ("HOME", stage.stage.home_directory().into_os_string()),
        ("PATH", stage.stage.path_with_the_programs()),
        ("COMPOSE_PROJECT_NAME", OsString::from("shop")),
    ];
    stage.start_daemon_again_with_only(&variables);
    stage.write_project_config("[worktree]\nteardown = [\"true\"]\n");
    let mut client = client_with_the_project(&stage).await;

    finished_check(&stage, &mut client).await;
    let name_is_not_listed = soon(client.project_readiness(PROJECT)).await.unwrap();
    stage.write_project_config(
        "[worktree]\nteardown = [\"true\"]\n\n[safety]\nenv = [\"COMPOSE_PROJECT_NAME\"]\n",
    );
    finished_check(&stage, &mut client).await;
    let name_is_listed = soon(client.project_readiness(PROJECT)).await.unwrap();

    assert_eq!(name_is_not_listed.runs.isolation.stack_name, None);
    assert!(!name_is_not_listed.runs.have_a_problem());
    assert_eq!(name_is_listed.runs.isolation.state, PointState::Problem);
    assert_eq!(
        name_is_listed.runs.isolation.stack_name,
        Some(FixedStackName {
            name: "shop".to_owned(),
            place: StackNamePlace::EnvironmentOfTheDaemon,
        })
    );
}

#[tokio::test]
async fn variables_that_the_commit_names_but_the_commands_do_not_get_are_remarks_and_a_draft() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let mut stage = stage();
    stage.stop_daemon();
    let variables = [
        ("HOME", stage.stage.home_directory().into_os_string()),
        ("PATH", stage.stage.path_with_the_programs()),
        ("DATABASE_URL", OsString::from(SECRET_VALUE)),
        ("QUEUE_URL", OsString::from(SECRET_VALUE)),
        ("MAIL_URL", OsString::from(SECRET_VALUE)),
        ("HTTPS_PROXY", OsString::from(SECRET_VALUE)),
        ("SSH_AUTH_SOCK", OsString::from(SECRET_VALUE)),
        ("SSL_CERT_FILE", OsString::from(SECRET_VALUE)),
    ];
    stage.start_daemon_again_with_only(&variables);
    stage.commit_into_repository("app/models.py", "url = os.environ['DATABASE_URL']\n");
    stage.commit_into_repository("docs/deploy.md", "Set SSL_CERT_FILE first.\n");
    stage.commit_into_repository("config/db.yml", "url: $DATABASE_URL\nqueue: $queue_url\n");
    stage.commit_into_repository(".gitignore", "QUEUE_URL\n");
    stage.commit_into_repository(".dockerignore", "MAIL_URL\n");
    let mut client = client_with_the_project(&stage).await;

    finished_check(&stage, &mut client).await;
    let without_a_list = soon(client.project_readiness(PROJECT)).await.unwrap();
    let config_with_a_list =
        "[safety]\nenv = [\"DATABASE_URL\", \"CACHE_URL\", \"HTTPS_PROXY\", \"SSL_CERT_FILE\"]\n";
    stage.write_project_config(config_with_a_list);
    finished_check(&stage, &mut client).await;
    let with_a_list = soon(client.project_readiness(PROJECT)).await.unwrap();

    let names =
        |names: &[&str]| -> Vec<String> { names.iter().map(|name| (*name).to_owned()).collect() };
    assert_eq!(
        without_a_list.quick.environment,
        EnvironmentPoint {
            state: PointState::Ok,
            passed: names(&["HOME", "PATH"]),
            named_but_not_set: Vec::new(),
            not_passed: vec![
                MentionedVariable {
                    name: "DATABASE_URL".to_owned(),
                    file: "app/models.py".to_owned(),
                },
                MentionedVariable {
                    name: "SSL_CERT_FILE".to_owned(),
                    file: "docs/deploy.md".to_owned(),
                },
            ],
            may_be_needed: names(&["HTTPS_PROXY", "SSH_AUTH_SOCK"]),
        }
    );
    assert_eq!(
        with_a_list.quick.environment,
        EnvironmentPoint {
            state: PointState::Ok,
            passed: names(&[
                "DATABASE_URL",
                "HOME",
                "HTTPS_PROXY",
                "PATH",
                "SSL_CERT_FILE"
            ]),
            named_but_not_set: names(&["CACHE_URL"]),
            not_passed: Vec::new(),
            may_be_needed: names(&["SSH_AUTH_SOCK"]),
        }
    );
    assert!(
        without_a_list
            .draft
            .contains("\n[safety]\n# Proposed by `artel project check`:\n# Not turned on, the check went without these variables:\n# env = [\"DATABASE_URL\", \"SSL_CERT_FILE\"]\n"),
        "{}",
        without_a_list.draft
    );
    assert!(
        with_a_list.draft.starts_with(config_with_a_list) && !with_a_list.draft.contains("# env"),
        "{}",
        with_a_list.draft
    );
    for report in [&without_a_list, &with_a_list] {
        assert!(
            !serde_json::to_string(&report.quick)
                .unwrap()
                .contains(SECRET_VALUE)
        );
        assert!(!report.draft.contains(SECRET_VALUE));
    }
}

#[tokio::test]
async fn a_broken_template_of_the_project_is_named_in_the_report() {
    let stage = stage();
    stage.commit_into_repository("Makefile", MAKEFILE);
    stage.stage.write_into_data_directory(
        &format!("projects/{PROJECT}/workflows/broken.toml"),
        "name = \"broken\"\n",
    );
    let mut client = client_with_the_project(&stage).await;

    finished_check(&stage, &mut client).await;
    let commands = soon(client.project_readiness(PROJECT))
        .await
        .unwrap()
        .quick
        .commands;

    assert_eq!(commands.state, PointState::Problem);
    assert_eq!(commands.unreadable.len(), 1);
    assert_eq!(commands.unreadable[0].file, "workflows/broken.toml");
    assert_eq!(commands.gate.len(), 3);
}

#[tokio::test]
async fn the_report_names_what_stayed_out_of_the_check_and_which_tasks_are_open() {
    let stage = stage();
    let repository = stage.repository();
    stage.commit_into_repository("Makefile", MAKEFILE);
    stage.write_workflow("feature", ONE_STEP);
    let mut client = client_with_the_project(&stage).await;
    let abandoned_task = created_task(&mut client, "feature").await;
    soon(client.abandon_task(&abandoned_task)).await.unwrap();
    let open_task = created_task(&mut client, "feature").await;
    write(&repository.join("Makefile"), "nothing:\n");
    write(&repository.join("drafts/one.txt"), "one\n");
    write(&repository.join("drafts/two.txt"), "two\n");

    finished_check(&stage, &mut client).await;
    let quick = soon(client.project_readiness(PROJECT)).await.unwrap().quick;

    assert_eq!(quick.uncommitted_files, 3);
    assert_eq!(quick.open_tasks, [open_task.task]);
    assert_eq!(
        quick.commands.gate.len(),
        3,
        "the commit is checked and not the edited Makefile"
    );
}

#[tokio::test]
async fn the_check_leaves_the_settings_the_repository_and_the_tasks_as_they_were() {
    let stage = stage();
    let repository = stage.repository();
    stage.commit_into_repository(".gitignore", ".env\n");
    stage.commit_into_repository(".env.example", "TOKEN=\n");
    write(&repository.join(".env"), &format!("TOKEN={SECRET_VALUE}\n"));
    let mut client = client_with_the_project(&stage).await;
    let git_files = ["config", "HEAD", "index", "info/exclude"];
    let contents_of_git_files =
        || git_files.map(|file| fs::read(repository.join(".git").join(file)).unwrap());
    let git_lists = || {
        ["branch --all", "worktree list", "stash list"]
            .map(|list| git(&repository, list.split(' ').collect::<Vec<_>>().as_slice()))
    };
    let lists_before = git_lists();
    write(&repository.join("README.md"), "Demo\n");
    let git_files_before = contents_of_git_files();
    let revision_before = stage.stage.data_revision();
    let events_before = stage.events().len();

    finished_check(&stage, &mut client).await;
    soon(client.list_projects()).await.unwrap();

    assert_eq!(stage.stage.data_revision(), revision_before);
    assert_eq!(stage.stage.uncommitted_changes_of_data(), "");
    assert_eq!(contents_of_git_files(), git_files_before);
    assert_eq!(git_lists(), lists_before);
    let events_of_the_check = stage.events().split_off(events_before);
    assert_eq!(
        names_of(&events_of_the_check),
        [
            "readiness_started",
            "readiness_points_found",
            "readiness_finished"
        ]
    );
    assert!(
        events_of_the_check
            .iter()
            .all(|event| event.occurrence.task.is_none())
    );
    let search_for_the_secret = Command::new("grep")
        .args(["--recursive", "--quiet", "--fixed-strings", SECRET_VALUE])
        .arg(stage.stage.data_directory().join("projects"))
        .status()
        .unwrap();
    assert_eq!(search_for_the_secret.code(), Some(1));
}

#[tokio::test]
async fn a_second_start_joins_the_check_that_runs() {
    let stage = stage();
    let held = HeldRepository::of(&stage);
    let mut client = client_with_the_project(&stage).await;
    let mut other_client = client_after_a_restart(&stage).await;

    let first = soon(client.check_project(PROJECT)).await.unwrap();
    held.wait_until_reached();
    let second = soon(other_client.check_project(PROJECT)).await.unwrap();
    held.release();
    wait_for(&stage, 1, "readiness_finished");
    let after_the_end = soon(client.check_project(PROJECT)).await.unwrap();
    wait_for(&stage, 2, "readiness_finished");

    assert!(!first.was_already_running);
    assert!(second.was_already_running);
    assert_eq!(second.started_by_event, first.started_by_event);
    assert!(!after_the_end.was_already_running);
    assert_eq!(
        names_of(&readiness_events(&stage)),
        [
            "readiness_started",
            "readiness_points_found",
            "readiness_finished",
            "readiness_started",
            "readiness_points_found",
            "readiness_finished",
        ]
    );
    assert_eq!(
        readiness_events(&stage)[0].sequence_number,
        first.started_by_event
    );
}

#[tokio::test]
async fn a_stopped_check_leaves_the_earlier_report_the_last_one_and_its_own_result_is_dropped() {
    let stage = stage();
    let mut client = client_with_the_project(&stage).await;
    finished_check(&stage, &mut client).await;
    let earlier_report = soon(client.project_readiness(PROJECT)).await.unwrap();
    let held = HeldRepository::of(&stage);
    let started = soon(client.check_project(PROJECT)).await.unwrap();
    held.wait_until_reached();

    let stopped = soon(client.stop_project_check(PROJECT)).await.unwrap();
    let stopped_again = soon(client.stop_project_check(PROJECT)).await.unwrap();
    let too_early = refusal_of(soon(client.check_project(PROJECT)).await);
    held.release();
    wait_for(&stage, 1, "readiness_cancelled");
    let report_after_the_stop = soon(client.project_readiness(PROJECT)).await.unwrap();
    let nothing_to_stop = refusal_of(soon(client.stop_project_check(PROJECT)).await);
    stage.commit_into_repository("Makefile", MAKEFILE);
    finished_check(&stage, &mut client).await;
    let events = readiness_events(&stage);
    let next_report = soon(client.project_readiness(PROJECT)).await.unwrap();

    assert_eq!(stopped.started_by_event, started.started_by_event);
    assert_eq!(stopped_again, stopped);
    assert_eq!(
        too_early,
        "the last readiness check of project `web` is being cleared away: \
         its commands end and its working copies are removed, try again after that"
    );
    assert_eq!(report_after_the_stop, earlier_report);
    assert_eq!(
        nothing_to_stop,
        "no readiness check of project `web` runs now"
    );
    assert_eq!(
        cancellations(&stage),
        [ReadinessCancellation::StoppedByTheHuman]
    );
    assert_eq!(
        names_of(&events)[3..8],
        [
            "readiness_started",
            "readiness_cancelled",
            "readiness_started",
            "readiness_points_found",
            "readiness_runs_planned",
        ]
    );
    assert_eq!(
        next_report.quick.commit,
        git(&stage.repository(), &["rev-parse", "HEAD"])
    );
}

#[tokio::test]
async fn the_last_report_outlives_the_daemon_and_a_check_it_left_is_cancelled() {
    let _place = Place::on_its_own();
    let mut stage = stage();
    let mut client = client_with_the_project(&stage).await;
    finished_check(&stage, &mut client).await;
    let report = soon(client.project_readiness(PROJECT)).await.unwrap();
    let held = HeldRepository::of(&stage);
    soon(client.check_project(PROJECT)).await.unwrap();
    held.wait_until_reached();

    stage.kill_daemon();
    held.release();
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    let report_after_the_restart = soon(client.project_readiness(PROJECT)).await.unwrap();
    let names_after_the_restart = names_of(&stage.events_since_the_last_start_of_the_daemon());
    finished_check(&stage, &mut client).await;

    assert_eq!(report_after_the_restart, report);
    assert_eq!(
        cancellations(&stage),
        [ReadinessCancellation::LeftByTheDaemon]
    );
    assert_eq!(
        names_after_the_restart,
        ["daemon_started", "readiness_cancelled"]
    );
}

#[tokio::test]
async fn a_check_of_a_project_taken_out_of_the_config_is_cancelled_when_the_project_returns() {
    let stage = stage();
    let held = HeldRepository::of(&stage);
    let mut client = client_with_the_project(&stage).await;
    let config_with_the_project = stage.stage.shared_config();
    soon(client.check_project(PROJECT)).await.unwrap();
    held.wait_until_reached();

    stage.stage.write_shared_config("");
    assert!(soon(client.list_projects()).await.unwrap().is_empty());
    held.release();
    let unknown_project = refusal_of(soon(client.check_project(PROJECT)).await);
    write(&stage.stage.shared_config_file(), &config_with_the_project);
    soon(client.list_projects()).await.unwrap();
    wait_for(&stage, 1, "readiness_cancelled");
    finished_check(&stage, &mut client).await;

    assert_eq!(unknown_project, "project `web` is not registered");
    assert_eq!(
        cancellations(&stage),
        [ReadinessCancellation::LeftByTheDaemon]
    );
}

#[tokio::test]
async fn a_check_that_cannot_be_made_is_cancelled_with_the_failure() {
    let stage = stage();
    let mut client = client_with_the_project(&stage).await;
    let no_report_yet = refusal_of(soon(client.project_readiness(PROJECT)).await);
    stage.write_project_config("[worktree]\nbase = \"no-such-branch\"\n");

    soon(client.check_project(PROJECT)).await.unwrap();
    wait_for(&stage, 1, "readiness_cancelled");

    assert_eq!(
        no_report_yet,
        "project `web` has no readiness report yet: run `artel project check web`"
    );
    let cancellations = cancellations(&stage);
    let [ReadinessCancellation::Failed { failure }] = cancellations.as_slice() else {
        panic!("the check was expected to fail once: {cancellations:?}");
    };
    assert!(failure.contains("no-such-branch"), "{failure}");
}

#[tokio::test]
async fn settings_that_do_not_load_are_refused_before_the_check_starts() {
    let stage = stage();
    let mut client = client_with_the_project(&stage).await;
    stage.write_project_config("[worktree]\nsetup = \"npm ci\"\n");

    let refusal = refusal_of(soon(client.check_project(PROJECT)).await);

    assert!(refusal.contains("setup"), "{refusal}");
    assert!(readiness_events(&stage).is_empty());
}
