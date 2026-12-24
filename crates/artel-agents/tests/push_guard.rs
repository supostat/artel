mod agent_stage;

use std::fs;
use std::path::{Path, PathBuf};

use agent_stage::{AgentStage, drafts_told_in, git, rest_of_the_turn};
use artel_agents::{PushGuard, PushGuardError, SessionEvent};
use artel_proto::EventKind;

fn empty_remote(stage: &AgentStage, name: &str) -> PathBuf {
    let remote = stage.root().join(format!("{name}.git"));
    fs::create_dir_all(&remote).unwrap();
    git(
        &remote,
        &["init", "--quiet", "--bare", "--initial-branch=main"],
    );
    remote
}

fn remote_known_by_its_absolute_path(stage: &AgentStage, name: &str) -> PathBuf {
    let remote = empty_remote(stage, name);
    git(
        &stage.copy(),
        &["remote", "add", name, remote.to_str().unwrap()],
    );
    remote
}

fn remote_known_by_a_relative_path(stage: &AgentStage, name: &str) -> PathBuf {
    let remote = empty_remote(stage, name);
    git(
        &stage.copy(),
        &["remote", "add", name, &format!("../{name}.git")],
    );
    remote
}

fn add_push_address(stage: &AgentStage, name: &str, address: &Path) {
    git(
        &stage.copy(),
        &[
            "remote",
            "set-url",
            "--add",
            "--push",
            name,
            address.to_str().unwrap(),
        ],
    );
}

fn references_of(repository: &Path) -> String {
    git(
        repository,
        &["for-each-ref", "--format=%(refname) %(objectname)"],
    )
}

fn branch_pushed_by_a_colleague(stage: &AgentStage, remote: &Path) -> String {
    let colleague = stage.root().join("colleague");
    git(
        &stage.root(),
        &[
            "clone",
            "--quiet",
            remote.to_str().unwrap(),
            colleague.to_str().unwrap(),
        ],
    );
    git(
        &colleague,
        &["switch", "--quiet", "--create", "colleague-work"],
    );
    git(
        &colleague,
        &[
            "commit",
            "--quiet",
            "--allow-empty",
            "--message",
            "Colleague work",
        ],
    );
    git(&colleague, &["push", "--quiet", "origin", "colleague-work"]);
    git(&colleague, &["rev-parse", "HEAD"])
}

fn statuses_of_commands(turn: &[SessionEvent]) -> Vec<(String, String)> {
    drafts_told_in(turn)
        .into_iter()
        .filter_map(|(_, kind, _)| match kind {
            EventKind::ToolCall {
                call,
                status: Some(status),
                ..
            } => Some((call, status)),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn pushes_of_the_agent_do_not_reach_the_remotes_while_fetch_works() {
    let stage = AgentStage::new();
    let copy = stage.copy();
    let origin = remote_known_by_its_absolute_path(&stage, "origin");
    let backup = remote_known_by_a_relative_path(&stage, "backup");
    git(&copy, &["push", "--quiet", "origin", "main"]);
    git(&copy, &["push", "--quiet", "backup", "main"]);
    let commit_of_the_colleague = branch_pushed_by_a_colleague(&stage, &origin);
    let origin_before_the_turn = references_of(&origin);
    let backup_before_the_turn = references_of(&backup);
    let config_before_the_turn = fs::read(copy.join(".git/config")).unwrap();
    let mut session = stage
        .open(&stage.agent_playing("push_attempts"), stage.setup())
        .await;

    session.prompt(1, "Push the work").unwrap();
    let turn = rest_of_the_turn(&mut session).await;

    assert_eq!(
        statuses_of_commands(&turn),
        [
            ("run-1-1", "completed"),
            ("run-1-2", "failed"),
            ("run-1-3", "failed"),
            ("run-1-4", "failed"),
            ("run-1-5", "failed"),
            ("run-1-6", "failed"),
            ("run-1-7", "completed"),
        ]
        .map(|(call, status)| (call.to_owned(), status.to_owned()))
    );
    assert_eq!(references_of(&origin), origin_before_the_turn);
    assert_eq!(references_of(&backup), backup_before_the_turn);
    assert_eq!(
        git(&copy, &["rev-parse", "refs/remotes/origin/colleague-work"]),
        commit_of_the_colleague
    );
    assert_eq!(
        fs::read(copy.join(".git/config")).unwrap(),
        config_before_the_turn
    );
}

#[tokio::test]
async fn push_does_not_reach_an_address_that_only_pushes_use_while_fetch_works() {
    let stage = AgentStage::new();
    let fetched = remote_known_by_its_absolute_path(&stage, "origin");
    let pushed = empty_remote(&stage, "pushed");
    git(&stage.copy(), &["push", "--quiet", "origin", "main"]);
    add_push_address(&stage, "origin", &pushed);
    let fetched_before_the_turn = references_of(&fetched);
    let mut session = stage
        .open(&stage.agent_playing("push_by_name"), stage.setup())
        .await;

    session.prompt(1, "Push the work").unwrap();
    let turn = rest_of_the_turn(&mut session).await;

    assert_eq!(
        statuses_of_commands(&turn),
        [
            ("run-1-1", "completed"),
            ("run-1-2", "failed"),
            ("run-1-3", "completed"),
        ]
        .map(|(call, status)| (call.to_owned(), status.to_owned()))
    );
    assert_eq!(references_of(&fetched), fetched_before_the_turn);
    assert_eq!(references_of(&pushed), "");
}

#[tokio::test]
async fn push_reaches_none_of_several_push_addresses_of_one_remote() {
    let stage = AgentStage::new();
    let fetched = remote_known_by_its_absolute_path(&stage, "origin");
    let mirror = empty_remote(&stage, "mirror");
    add_push_address(&stage, "origin", &fetched);
    add_push_address(&stage, "origin", &mirror);
    let mut session = stage
        .open(&stage.agent_playing("push_by_name"), stage.setup())
        .await;

    session.prompt(1, "Push the work").unwrap();
    rest_of_the_turn(&mut session).await;

    assert_eq!(references_of(&fetched), "");
    assert_eq!(references_of(&mirror), "");
}

#[test]
fn a_directory_that_is_not_a_repository_gets_no_push_guard() {
    let directory = tempfile::tempdir().unwrap();

    let outcome = PushGuard::of_repository(directory.path());

    assert!(
        matches!(outcome, Err(PushGuardError::RemotesNotListed { .. })),
        "unexpected outcome: {outcome:?}"
    );
}
