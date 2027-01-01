#![cfg(target_os = "linux")]

mod agent_stage;

use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use agent_stage::{ARGUMENTS_BEFORE_THE_NOTE, AgentStage, arteld};
use artel_agents::KeeperCommand;
use rustix::process::{Pid, Signal, kill_process_group};
use tokio::runtime::Handle;

const LONGEST_WAIT: Duration = Duration::from_secs(10);
const PAUSE_BETWEEN_LOOKS: Duration = Duration::from_millis(1);
const DIRECTORIES_THAT_MAKE_THE_SEARCH_LONG: usize = 40_000;

fn keeper_that_searches_long_for_its_agent(stage: &AgentStage) -> KeeperCommand {
    let script = format!(
        "PATH=\"{}$PATH\"; export PATH; exec '{}' {} \"$@\"",
        "/0:".repeat(DIRECTORIES_THAT_MAKE_THE_SEARCH_LONG),
        arteld().display(),
        ARGUMENTS_BEFORE_THE_NOTE.join(" "),
    );
    KeeperCommand {
        program: PathBuf::from("sh"),
        arguments: vec!["-c".to_owned(), script, "keeper".to_owned()],
        ..stage.keeper()
    }
}

fn parent_of(process: &str) -> Option<String> {
    let stat = fs::read_to_string(format!("/proc/{process}/stat")).ok()?;
    let (_, after_the_name) = stat.rsplit_once(") ")?;
    after_the_name.split(' ').nth(1).map(str::to_owned)
}

fn program_of(process: &str) -> Option<PathBuf> {
    fs::read_link(format!("/proc/{process}/exe")).ok()
}

fn has_a_child_that_is_not_the_agent_yet(keeper: u32) -> bool {
    let keeper = keeper.to_string();
    fs::read_dir("/proc").unwrap().any(|entry| {
        let process = entry.unwrap().file_name().into_string().unwrap();
        parent_of(&process).as_ref() == Some(&keeper)
            && program_of(&process).is_some_and(|program| Some(program) == program_of(&keeper))
    })
}

fn happens_in_time(mut condition: impl FnMut() -> bool) -> bool {
    let waiting_since = Instant::now();
    while waiting_since.elapsed() < LONGEST_WAIT {
        if condition() {
            return true;
        }
        thread::sleep(PAUSE_BETWEEN_LOOKS);
    }
    false
}

#[tokio::test]
async fn agent_ended_while_its_keeper_starts_it_ends_in_time() {
    let stage = AgentStage::new();
    let process = stage
        .start_kept_by(
            &keeper_that_searches_long_for_its_agent(&stage),
            &stage.agent_started_by_shell("exec sleep 600"),
        )
        .await
        .unwrap();
    let the_keeper_is_noted = || !stage.keeper_notes().read().unwrap().is_empty();
    assert!(happens_in_time(the_keeper_is_noted));
    let keeper = stage.keeper_notes().read().unwrap()[0].pid;
    let the_agent_is_being_started = || has_a_child_that_is_not_the_agent_yet(keeper);
    assert!(happens_in_time(the_agent_is_being_started));

    let runtime = Handle::current();
    let ending = thread::spawn(move || {
        let _context_of_the_runtime = runtime.enter();
        drop(process);
    });
    let ended_in_time = happens_in_time(|| ending.is_finished());
    if !ended_in_time {
        let group = Pid::from_raw(i32::try_from(keeper).unwrap()).unwrap();
        kill_process_group(group, Signal::KILL).unwrap();
    }
    ending.join().unwrap();

    assert!(ended_in_time, "arteld still waits for keeper {keeper}");
    assert_eq!(stage.lost_keepers(), []);
    assert_eq!(stage.keeper_notes().read().unwrap(), []);
}
