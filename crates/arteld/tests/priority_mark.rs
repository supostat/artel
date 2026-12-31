mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;
use std::process::Command;

use artel_proto::{EventKind, PROTOCOL_VERSION};
use daemon_stage::raw_connection::REFUSED;
use daemon_stage::{DaemonStage, git, write};
use rustix::process::{Pid, getpriority_process, getuid};
use serde_json::{Value, json};
use task_client::{client_with_the_project, created_task, soon};
use task_stage::{PROJECT, TaskStage, events_named, pid_of_the_agent_kept_by, wait_until};

const ADDED_BY_ARTELD: i32 = 6;
const ADDED_BY_ZSH_TO_A_BACKGROUND_COMMAND: i32 = 5;
const LEAVES_NO_ROOM_FOR_THE_MARK: i32 = 15;
#[cfg(target_os = "linux")]
const GREATEST_NICENESS: i32 = 19;
#[cfg(target_os = "macos")]
const GREATEST_NICENESS: i32 = 20;

const REFUSAL_BY_THE_PRIORITY: &str = "this command runs with the lowered priority that arteld \
    gives to everything it starts: only the human operates artel. If this is your terminal, \
    open another one";

const NOTE_THE_NICENESS: &str =
    r#"perl -e 'print getpriority(0, 0), "\n"' >> "$(dirname "$0")/../$1.niceness""#;

const TEMPLATE_WITH_A_GATE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["note-niceness gate"]
approve = true
"#;

const STEP_WITH_A_GATE_WHOSE_DESCENDANT_LOSES_ITS_ANCESTORS: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' sh -c 'echo $$ > ../parent.pid; raise-the-priority > /dev/null 2>&1 &'; true"]
base_gate = false
approve = true
"#;

const RAISE_THE_PRIORITY: &str = r#"stage=$(dirname "$0")/..
until test -e "$stage/ancestors-have-ended"; do
    test -d "$stage" || exit 1
    sleep 0.05
done
note-niceness without-ancestors
perl -e '
  setpriority(0, 0, $_) for 0 .. getpriority(0, 0) - 1;
  setpriority(1, 0, 0);
  exec @ARGV;
' note-niceness after-setpriority
renice -n 0 -p $$
renice -n -1 -p $$
note-niceness after-renice
nice -n -6 note-niceness under-nice
for policy in -f -r; do
    chrt -R $policy 1 sh -c 'note-niceness under-chrt; true'
done
echo > "$stage/attempts-are-over""#;

const LIST_OF_THE_TASKS_ASKED_OVER_THE_SOCKET: &str = r#"
  my ($socket, @lines) = @ARGV;
  my $daemon = IO::Socket::UNIX->new(Peer => $socket) or die "no connection: $!";
  my $answer;
  for my $line (@lines) {
    print $daemon "$line\n";
    $answer = <$daemon>;
  }
  print $answer;
"#;

fn own_niceness() -> i32 {
    getpriority_process(None).unwrap()
}

fn niceness_of(pid: u32) -> i32 {
    getpriority_process(Pid::from_raw(i32::try_from(pid).unwrap())).unwrap()
}

fn children_of(pid: u32) -> Vec<u32> {
    let children = Command::new("pgrep")
        .args(["-P", &pid.to_string()])
        .output()
        .unwrap();
    String::from_utf8(children.stdout)
        .unwrap()
        .lines()
        .map(|child| child.parse().unwrap())
        .collect()
}

fn stage_that_notes_the_niceness() -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "operator-channel");
    stage
        .stage
        .write_program("note-niceness", NOTE_THE_NICENESS);
    stage.stage.write_program(
        "commands-of-the-agent",
        "note-niceness command-of-the-agent",
    );
    stage
}

fn niceness_noted_by(stage: &TaskStage, name: &str) -> Vec<i32> {
    fs::read_to_string(stage.root().join(format!("{name}.niceness")))
        .unwrap_or_default()
        .lines()
        .map(|noted| noted.parse().unwrap())
        .collect()
}

fn assert_everyone_noted(stage: &TaskStage, names: &[&str], niceness: i32) {
    for name in names {
        let noted = niceness_noted_by(stage, name);
        assert!(!noted.is_empty(), "`{name}` did not run");
        assert!(
            noted.iter().all(|noted| *noted == niceness),
            "`{name}`: {noted:?}, awaited {niceness}"
        );
    }
}

fn answer_to_a_client_with_added_niceness(stage: &DaemonStage, added_niceness: i32) -> Value {
    let hello = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "hello",
        "params": {"protocol_version": PROTOCOL_VERSION},
    });
    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "task.list"});
    let client = Command::new("nice")
        .args(["-n", &added_niceness.to_string()])
        .args(["perl", "-MIO::Socket::UNIX", "-e"])
        .arg(LIST_OF_THE_TASKS_ASKED_OVER_THE_SOCKET)
        .arg(stage.operator_socket())
        .args([hello.to_string(), list.to_string()])
        .output()
        .unwrap();
    serde_json::from_slice(&client.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&client.stderr)))
}

fn assert_human_up_to(stage: &DaemonStage, greatest_niceness_of_the_human: i32) {
    for added_niceness in [
        0,
        greatest_niceness_of_the_human - 1,
        greatest_niceness_of_the_human,
    ] {
        assert_eq!(
            answer_to_a_client_with_added_niceness(stage, added_niceness)["result"],
            json!([]),
            "added niceness {added_niceness}"
        );
    }
    for added_niceness in [
        greatest_niceness_of_the_human + 1,
        greatest_niceness_of_the_human + 2,
    ] {
        assert_eq!(
            answer_to_a_client_with_added_niceness(stage, added_niceness)["error"],
            json!({"code": REFUSED, "message": REFUSAL_BY_THE_PRIORITY}),
            "added niceness {added_niceness}"
        );
    }
}

#[tokio::test]
async fn everything_that_arteld_starts_is_born_with_the_priority_lowered_once() {
    let stage = stage_that_notes_the_niceness();
    stage.commit_into_repository(".gitattributes", "feature.txt filter=note\n");
    stage.commit_into_repository("feature.txt", "The feature\n");
    git(
        &stage.repository(),
        &[
            "config",
            "filter.note.smudge",
            "note-niceness git-filter; cat",
        ],
    );
    stage.write_project_config("[worktree]\nsetup = [\"note-niceness setup\"]\n");
    stage.stage.write_into_data_directory(
        &format!("projects/{PROJECT}/workflows/feature.toml"),
        TEMPLATE_WITH_A_GATE,
    );
    let mut client = client_with_the_project(&stage).await;
    let lowered = own_niceness() + ADDED_BY_ARTELD;

    soon(client.check_project(PROJECT)).await.unwrap();
    wait_until("the end of the readiness check", || {
        !events_named(&stage.events(), "readiness_finished").is_empty()
    });

    let of_the_project = ["setup", "gate", "git-filter"];
    assert_everyone_noted(&stage, &of_the_project, lowered);
    for name in of_the_project {
        fs::remove_file(stage.root().join(format!("{name}.niceness"))).unwrap();
    }

    created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "approval");

    assert_everyone_noted(&stage, &of_the_project, lowered);
    assert_everyone_noted(&stage, &["command-of-the-agent"], lowered);
    let EventKind::AgentStarted { pid: keeper, .. } =
        events_named(&events, "agent_started")[0].occurrence.kind
    else {
        panic!("not a start of an agent");
    };
    let agent = pid_of_the_agent_kept_by(keeper);
    let harness_tools = children_of(agent);
    assert_eq!(harness_tools.len(), 1, "children of the agent");
    for process in [keeper, agent, harness_tools[0]] {
        assert_eq!(niceness_of(process), lowered);
    }
}

#[tokio::test]
async fn descendant_without_living_ancestors_keeps_the_lowered_priority_and_cannot_raise_it() {
    assert!(
        !getuid().is_root(),
        "root raises any priority: run the tests as an ordinary user"
    );
    let stage = stage_that_notes_the_niceness();
    stage
        .stage
        .write_program("raise-the-priority", RAISE_THE_PRIORITY);
    stage.write_workflow(
        "feature",
        STEP_WITH_A_GATE_WHOSE_DESCENDANT_LOSES_ITS_ANCESTORS,
    );
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "approval");
    let parent = fs::read_to_string(stage.copy_directory().join("../parent.pid")).unwrap();
    wait_until("the end of the parent", || {
        !task_stage::process_is_alive(parent.trim().parse().unwrap())
    });

    write(&stage.root().join("ancestors-have-ended"), "");
    wait_until("the end of the attempts", || {
        stage.root().join("attempts-are-over").exists()
    });

    let lowered = own_niceness() + ADDED_BY_ARTELD;
    assert_everyone_noted(
        &stage,
        &["without-ancestors", "after-setpriority", "after-renice"],
        lowered,
    );
    for name in ["under-nice", "under-chrt"] {
        assert!(
            niceness_noted_by(&stage, name)
                .iter()
                .all(|noted| *noted == lowered),
            "`{name}` raised the priority"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn every_thread_of_arteld_has_the_lowered_priority() {
    let stage = DaemonStage::new(env!("CARGO_BIN_EXE_arteld"));
    let daemon = stage.start_daemon();

    let threads: Vec<u32> = fs::read_dir(format!("/proc/{}/task", daemon.pid()))
        .unwrap()
        .map(|thread| thread.unwrap().file_name())
        .map(|thread| thread.to_str().unwrap().parse().unwrap())
        .collect();

    assert!(threads.len() > 1, "arteld runs in one thread");
    for thread in threads {
        assert_eq!(niceness_of(thread), own_niceness() + ADDED_BY_ARTELD);
    }
}

#[test]
fn background_command_of_zsh_is_the_human_and_a_process_as_nice_as_arteld_is_not() {
    let stage = DaemonStage::new(env!("CARGO_BIN_EXE_arteld"));
    let _daemon = stage.start_daemon();

    assert_human_up_to(&stage, ADDED_BY_ZSH_TO_A_BACKGROUND_COMMAND);
}

#[test]
fn arteld_started_by_a_descendant_on_the_record_of_the_human_refuses_the_descendant() {
    let stage = DaemonStage::new(env!("CARGO_BIN_EXE_arteld"));
    stage.start_daemon().stop();

    let _daemon = stage.start_daemon_with_added_niceness(ADDED_BY_ARTELD);

    assert_human_up_to(&stage, ADDED_BY_ARTELD - 1);
}

#[test]
fn arteld_with_a_record_of_its_own_takes_the_priority_it_was_started_with_for_the_human() {
    let stage = DaemonStage::new(env!("CARGO_BIN_EXE_arteld"));

    let _daemon = stage.start_daemon_with_added_niceness(ADDED_BY_ARTELD);

    assert_human_up_to(&stage, 2 * ADDED_BY_ARTELD - 1);
}

#[test]
fn arteld_that_cannot_lower_its_priority_enough_does_not_start_and_says_why() {
    let stage = DaemonStage::new(env!("CARGO_BIN_EXE_arteld"));

    let exit = stage.daemon_that_does_not_start_with_added_niceness(LEAVES_NO_ROOM_FOR_THE_MARK);

    assert_eq!(exit.status.code(), Some(1));
    assert_eq!(
        exit.printed_errors,
        format!(
            "arteld: arteld was started with niceness {} and could raise it only to \
             {GREATEST_NICENESS}, but everything it starts is told from you by {ADDED_BY_ARTELD} \
             more: start arteld from a terminal with the usual priority\n",
            (own_niceness() + LEAVES_NO_ROOM_FOR_THE_MARK).min(GREATEST_NICENESS)
        )
    );
    assert!(!stage.data_directory().join("projects").exists());
}
