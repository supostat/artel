mod agent_stage;
mod kept_agent;
#[cfg(target_os = "macos")]
mod responsible_process;

use std::fs;
use std::io::{Read, Write};
use std::thread;

use agent_stage::{AgentStage, SCRIPTED_AGENT, acp_agent, task_of_the_stage};
use artel_agents::start_time_of_process;
use artel_core::daemon_record::KeeperNote;
use kept_agent::{KeptAgent, is_alive, session_of, wait_until};
use nix::unistd::getpgid;
use rustix::process::{Pid, Signal, kill_process, kill_process_group};

const PROGRAM_THAT_IS_NOWHERE: &str = "agent-that-is-nowhere";

fn group_of(process: Pid) -> Option<Pid> {
    let group = getpgid(Some(nix::unistd::Pid::from_raw(process.as_raw_pid()))).ok()?;
    Pid::from_raw(group.as_raw())
}

#[test]
fn agent_shares_the_group_and_the_session_of_its_keeper() {
    let kept_agent = KeptAgent::started_by_shell("echo $$ > agent.pid; exec sleep 600");
    let keeper = kept_agent.pid_of_the_keeper();
    let agent = kept_agent.pid_of_the_agent();

    assert_ne!(agent, keeper);
    assert_eq!(group_of(agent), Some(keeper));
    assert_eq!(session_of(agent), Some(keeper));
}

#[test]
fn streams_that_a_living_agent_closed_are_closed_for_arteld_too() {
    let mut kept_agent = KeptAgent::started_by_shell(
        "exec < /dev/null > /dev/null 2>&1; echo $$ > agent.pid; exec sleep 600",
    );
    let agent = kept_agent.pid_of_the_agent();
    let mut output = kept_agent.keeper.stdout.take().unwrap();
    let mut errors = kept_agent.keeper.stderr.take().unwrap();
    let input = kept_agent.keeper.stdin.take().unwrap();

    let reading = thread::spawn(move || {
        let mut printed = String::new();
        output.read_to_string(&mut printed).unwrap();
        errors.read_to_string(&mut printed).unwrap();
        printed
    });

    wait_until("the end of the output of the agent", || {
        reading.is_finished()
    });
    wait_until("the refusal of the input of the agent", || {
        (&input).write_all(b"\n").is_err()
    });
    assert_eq!(reading.join().unwrap(), "");
    assert!(is_alive(agent));
}

#[test]
fn ended_descendant_of_a_living_agent_does_not_stay_unreaped() {
    let kept_agent = KeptAgent::started_by_shell(
        "sh -c 'sleep 0.2 & echo $! > descendant.pid'; echo $$ > agent.pid; exec sleep 600",
    );
    let agent = kept_agent.pid_of_the_agent();
    let descendant = kept_agent.pid_in("descendant.pid");

    wait_until("the ended descendant to disappear", || {
        !is_alive(descendant)
    });

    assert!(is_alive(agent));
}

#[test]
fn descendants_of_an_agent_that_exits_end_with_it() {
    let (mut kept_agent, descendants) = KeptAgent::that_left_descendants_and_then(
        "until test -e the-end; do sleep 0.05; done; exit 7",
    );
    assert!(descendants.are_alive());

    kept_agent.let_go("the-end");

    assert!(kept_agent.exit_of_the_keeper().success());
    descendants.wait_for_the_end();
}

#[test]
fn descendants_of_a_killed_agent_end_with_it() {
    let (mut kept_agent, descendants) = KeptAgent::that_left_descendants_and_then("exec sleep 600");
    let agent = kept_agent.pid_of_the_agent();
    assert!(descendants.are_alive());

    kill_process(agent, Signal::KILL).unwrap();

    assert!(kept_agent.exit_of_the_keeper().success());
    descendants.wait_for_the_end();
}

#[test]
fn keeper_outlives_a_signal_to_its_whole_group_and_ends_what_the_signal_missed() {
    let (mut kept_agent, descendants) = KeptAgent::that_left_descendants_and_then("exec sleep 600");
    kept_agent.pid_of_the_agent();
    assert!(descendants.are_alive());

    kill_process_group(kept_agent.pid_of_the_keeper(), Signal::TERM).unwrap();

    assert!(kept_agent.exit_of_the_keeper().success());
    descendants.wait_for_the_end();
}

#[tokio::test]
async fn agent_whose_program_is_missing_is_refused_with_the_program_and_the_error_of_the_system() {
    let stage = AgentStage::new();
    let settings = stage.settings(&format!(
        "[agents.{SCRIPTED_AGENT}]\nkind = \"acp\"\ncommand = [{PROGRAM_THAT_IS_NOWHERE:?}]\n"
    ));

    let Err(failure) = stage.launch(&acp_agent(&settings, SCRIPTED_AGENT)).await else {
        panic!("an agent without a program opened a session");
    };

    assert_eq!(
        failure.reason,
        format!(
            "program `{PROGRAM_THAT_IS_NOWHERE}` could not be started: \
             No such file or directory (os error 2)"
        )
    );
    assert_eq!(failure.printed, "");
    assert_eq!(stage.keeper_notes().read().unwrap(), []);
    assert_eq!(stage.lost_keepers(), []);
}

#[test]
fn keeper_is_noted_from_before_the_start_of_its_agent_until_the_end_of_the_family() {
    let mut kept_agent = KeptAgent::started_by_shell(
        "ls keepers > seen-by-the-agent; echo $$ > agent.pid; \
         until test -e the-end; do sleep 0.05; done",
    );
    let keeper = Pid::as_raw_pid(kept_agent.pid_of_the_keeper()).unsigned_abs();
    kept_agent.pid_of_the_agent();
    let note = KeeperNote {
        pid: keeper,
        started_at: start_time_of_process(keeper).unwrap(),
        task: task_of_the_stage(),
        agent: SCRIPTED_AGENT.to_owned(),
    };

    assert_eq!(kept_agent.text_of("seen-by-the-agent").lines().count(), 1);
    assert_eq!(kept_agent.notes().read().unwrap(), [note]);

    kept_agent.let_go("the-end");

    assert!(kept_agent.exit_of_the_keeper().success());
    assert_eq!(kept_agent.notes().read().unwrap(), []);
}

#[tokio::test]
async fn keeper_that_cannot_note_itself_starts_no_agent_and_says_why() {
    let stage = AgentStage::new();
    let place_of_the_notes = stage.keeper_notes().directory().to_owned();
    fs::write(&place_of_the_notes, "not a directory").unwrap();
    let trace_of_the_agent = stage.root().join("started");
    let agent = stage.agent_started_by_shell(&format!("touch '{}'", trace_of_the_agent.display()));

    let Err(failure) = stage.launch(&agent).await else {
        panic!("an agent without a note opened a session");
    };

    assert!(
        failure.reason.starts_with(&format!(
            "the keeper of the agent could not note itself: record of arteld {}/",
            place_of_the_notes.display()
        )),
        "{}",
        failure.reason
    );
    assert!(!trace_of_the_agent.exists());
    assert_eq!(stage.lost_keepers(), []);
}

#[cfg(target_os = "macos")]
mod on_macos {
    use std::process::Command;

    use tempfile::TempDir;

    use super::agent_stage::arteld;
    use super::kept_agent::KeptAgent;
    use super::responsible_process::process_responsible_for;

    #[test]
    fn keeper_is_responsible_for_the_agent_and_for_what_the_agent_left() {
        let (kept_agent, descendants) = KeptAgent::that_left_descendants_and_then("exec sleep 600");
        let keeper = kept_agent.pid_of_the_keeper();

        for process in [
            keeper,
            kept_agent.pid_of_the_agent(),
            descendants.in_the_group,
            descendants.in_its_own_session,
        ] {
            assert_eq!(process_responsible_for(process), keeper);
        }
    }

    #[test]
    fn replaced_keeper_that_is_not_responsible_for_itself_starts_no_agent_and_says_why() {
        let directory = TempDir::new().unwrap();

        let outcome = Command::new(arteld())
            .args(["agent-keeper", "--replaced", "--", "keepers", "demo/1"])
            .args(["scripted", "touch", "started"])
            .current_dir(directory.path())
            .output()
            .unwrap();

        assert_eq!(outcome.status.code(), Some(1));
        assert_eq!(
            String::from_utf8(outcome.stderr).unwrap(),
            "the processes that the agent leaves behind could not be kept: \
             macOS did not make the keeper responsible for itself\n"
        );
        assert!(!directory.path().join("started").exists());
        assert!(!directory.path().join("keepers").exists());
    }
}
