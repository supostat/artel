use std::fs;
use std::os::unix::fs::PermissionsExt;

use artel_proto::EventKind;

use crate::daemon_stage::{git, write};
use crate::task_stage::{TaskStage, events_named, wait_until};

pub const STEP_WITH_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["test -f feature.txt"]
base_gate = false
"#;

const SIGNING_PROGRAM_THAT_HOLDS_A_REBASE: &str = r#"#!/bin/sh
cat > /dev/null
stage=$(dirname "$0")
if test -d "$(git rev-parse --git-path rebase-merge)" && ! test -f "$stage/sync-may-pass"; then
  touch "$stage/sync-is-held"
  sleep 600
fi
echo '[GNUPG:] SIG_CREATED ' >&2
echo '-----BEGIN PGP SIGNATURE-----'
echo 'signed by the demo program'
echo '-----END PGP SIGNATURE-----'
"#;

pub fn stage_with_a_held_sync(settings_of_the_copy: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "work-committed-at-once");
    stage.write_workflow("feature", STEP_WITH_A_GATE);
    let commit_to_main = stage.shell_command_committing_into_repository("main.txt", "from main");
    stage.write_project_config(&format!(
        "[worktree]\nsetup = [{commit_to_main:?}]\n{settings_of_the_copy}"
    ));
    let signing_program = stage.root().join("signing-program");
    write(&signing_program, SIGNING_PROGRAM_THAT_HOLDS_A_REBASE);
    fs::set_permissions(&signing_program, fs::Permissions::from_mode(0o755)).unwrap();
    for (setting, value) in [
        ("commit.gpgSign", "true"),
        ("gpg.program", signing_program.to_str().unwrap()),
    ] {
        git(&stage.repository(), &["config", setting, value]);
    }
    stage
}

pub fn wait_until_the_sync_is_held(stage: &TaskStage) -> u32 {
    let sync_is_held = stage.root().join("sync-is-held");
    wait_until("the hold of the sync", || sync_is_held.exists());
    let events = stage.events_with(1, "branch_sync_started");
    let EventKind::BranchSyncStarted { pid, .. } = events_named(&events, "branch_sync_started")[0]
        .occurrence
        .kind
    else {
        panic!("{events:#?}");
    };
    pid
}

pub fn let_the_sync_pass(stage: &TaskStage) {
    fs::write(stage.root().join("sync-may-pass"), "").unwrap();
}
