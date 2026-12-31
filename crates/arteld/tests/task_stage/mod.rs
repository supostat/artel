#![allow(dead_code)]

use std::ffi::OsString;
use std::fs;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use artel_agents::start_time_of_process;
use artel_fake_agent::{ScenarioState, workspace_binary};
use artel_proto::{Event, EventKind};
use jiff::Timestamp;
use rustix::process::{Pid, Signal, test_kill_process};

use crate::daemon_stage::{DaemonStage, LONGEST_WAIT, RunningDaemon, git, write};

pub const PROJECT: &str = "web";
pub const TASK_TITLE: &str = "Add the cursor";
pub const SCRIPTED_AGENT: &str = "scripted";

const PAUSE_BETWEEN_LOOKS: Duration = Duration::from_millis(20);

const GIT_THAT_HOLDS_THE_FIRST_CHECKPOINT: &str = r#"stage=$(dirname "$(dirname "$0")")
PATH=${PATH#*:}
export PATH
case "$*" in
  "update-ref refs/checkpoints/1/1 "* | *" update-ref refs/checkpoints/1/1 "*)
    touch "$stage/checkpoint-is-held"
    until test -f "$stage/checkpoint-may-pass"; do sleep 0.05; done
    ;;
esac
exec git "$@"
"#;

pub struct TaskStage {
    daemon: Option<RunningDaemon>,
    pub stage: DaemonStage,
}

pub struct ScriptedAgent<'names> {
    pub name: &'names str,
    pub scenario: &'names str,
    pub permission_mode: Option<&'names str>,
}

impl TaskStage {
    pub fn with_one_agent(arteld: impl Into<PathBuf>, scenario: &str) -> Self {
        Self::with_agents(
            arteld,
            &[(SCRIPTED_AGENT, scenario)],
            &format!("implement = [{SCRIPTED_AGENT:?}]"),
        )
    }

    pub fn with_agents(
        arteld: impl Into<PathBuf>,
        agents_and_scenarios: &[(&str, &str)],
        roles: &str,
    ) -> Self {
        Self::with_described_agents(arteld, &described(agents_and_scenarios), roles)
    }

    pub fn with_described_agents(
        arteld: impl Into<PathBuf>,
        agents: &[ScriptedAgent<'_>],
        roles: &str,
    ) -> Self {
        let stage = DaemonStage::new(arteld);
        let mut shared_config = String::new();
        for ScriptedAgent {
            name,
            scenario,
            permission_mode,
        } in agents
        {
            shared_config.push_str(&format!(
                "[agents.{name}]\nkind = \"acp\"\ncommand = [{:?}, \"--scenario\", {:?}, \"--state\", {:?}]\nenv = [\"PATH\"]\n",
                fake_agent(),
                scenario_file(scenario),
                state_directory_of(&stage, name),
            ));
            if let Some(permission_mode) = permission_mode {
                shared_config.push_str(&format!("permission_mode = {permission_mode:?}\n"));
            }
        }
        shared_config.push_str(&format!("[roles]\n{roles}\n"));
        stage.write_shared_config(&shared_config);
        stage.repository(REPOSITORY_DIRECTORY);
        Self {
            daemon: Some(stage.start_daemon()),
            stage,
        }
    }

    pub fn root(&self) -> PathBuf {
        self.stage.root()
    }

    pub fn repository(&self) -> PathBuf {
        self.stage.root().join(REPOSITORY_DIRECTORY)
    }

    pub fn commit_into_repository(&self, file: &str, contents: &str) {
        let repository = self.repository();
        write(&repository.join(file), contents);
        git(&repository, &["add", "--all"]);
        git(
            &repository,
            &["commit", "--quiet", "--message", &format!("Add {file}")],
        );
    }

    pub fn shell_command_committing_into_repository(&self, file: &str, contents: &str) -> String {
        format!(
            "cd '{}' && echo '{contents}' > {file} && git add {file} && \
             git -c user.name=Human -c user.email=human@example.com \
             commit --quiet --message 'Add {file}'",
            self.repository().display()
        )
    }

    pub fn shell_command_removing_from_repository(&self, file: &str) -> String {
        format!(
            "cd '{}' && git rm --quiet {file} && \
             git -c user.name=Human -c user.email=human@example.com \
             commit --quiet --message 'Remove {file}'",
            self.repository().display()
        )
    }

    pub fn write_workflow(&self, name: &str, steps: &str) {
        self.stage.write_into_data_directory(
            &format!("workflows/{name}.toml"),
            &format!("name = {name:?}\n{steps}"),
        );
    }

    pub fn write_project_config(&self, contents: &str) {
        self.stage
            .write_into_data_directory(&format!("projects/{PROJECT}/config.toml"), contents);
    }

    pub fn shell_command_playing(&self, scenario: &str) -> String {
        format!(
            "'{}' --scenario '{}' --state '{}'",
            fake_agent().display(),
            scenario_file(scenario).display(),
            state_directory_of(&self.stage, SCRIPTED_AGENT).display(),
        )
    }

    pub fn start_the_agent_by_shell(&self, script: &str) {
        self.stage.write_shared_config(&format!(
            "[agents.{SCRIPTED_AGENT}]\nkind = \"acp\"\ncommand = [\"sh\", \"-c\", {script:?}]\nenv = [\"PATH\"]\n\n[roles]\nimplement = [{SCRIPTED_AGENT:?}]\n"
        ));
    }

    pub fn state_of(&self, agent: &str) -> ScenarioState {
        ScenarioState::open(&state_directory_of(&self.stage, agent)).unwrap()
    }

    pub fn prompt_of_turn(&self, agent: &str, turn_of_the_agent: u64) -> String {
        let state = self.state_of(agent);
        wait_until("the prompt to reach the agent", || {
            state
                .prompt_of(turn_of_the_agent)
                .is_ok_and(|prompt| !prompt.is_empty())
        });
        state.prompt_of(turn_of_the_agent).unwrap()
    }

    pub fn events(&self) -> Vec<Event> {
        self.events_of(PROJECT)
    }

    pub fn events_of(&self, project: &str) -> Vec<Event> {
        let journal_directory = self
            .stage
            .data_directory()
            .join("projects")
            .join(project)
            .join("journal");
        let Ok(entries) = fs::read_dir(&journal_directory) else {
            return Vec::new();
        };
        let mut day_files: Vec<PathBuf> = entries
            .map(|entry| entry.unwrap().path())
            .filter(|file| {
                file.extension()
                    .is_some_and(|extension| extension == "jsonl")
            })
            .collect();
        day_files.sort();
        day_files
            .iter()
            .flat_map(|day_file| {
                let written = fs::read_to_string(day_file).unwrap();
                let written_whole = written
                    .rfind('\n')
                    .map_or("", |end_of_the_last_whole_line| {
                        &written[..end_of_the_last_whole_line]
                    });
                written_whole
                    .lines()
                    .map(|line| serde_json::from_str(line).unwrap())
                    .collect::<Vec<Event>>()
            })
            .collect()
    }

    pub fn events_since_the_last_start_of_the_daemon(&self) -> Vec<Event> {
        let events = self.events();
        let last_start = events
            .iter()
            .rposition(|event| matches!(event.occurrence.kind, EventKind::DaemonStarted { .. }))
            .expect("arteld recorded its start");
        events[last_start..].to_vec()
    }

    pub fn events_of_the_task(&self) -> Vec<Event> {
        self.events()
            .into_iter()
            .filter(|event| event.occurrence.task.is_some())
            .collect()
    }

    pub fn events_when(&self, awaited: &str, is_reached: impl Fn(&[Event]) -> bool) -> Vec<Event> {
        let waiting_since = Instant::now();
        loop {
            let events = self.events_of_the_task();
            if is_reached(&events) {
                return events;
            }
            assert!(
                waiting_since.elapsed() < LONGEST_WAIT,
                "{awaited} did not happen; the journal holds {:#?}",
                names_of(&events)
            );
            thread::sleep(PAUSE_BETWEEN_LOOKS);
        }
    }

    pub fn events_with(&self, count: usize, kind_name: &str) -> Vec<Event> {
        self.events_when(&format!("event `{kind_name}` number {count}"), |events| {
            events
                .iter()
                .filter(|event| name_of(event) == kind_name)
                .count()
                >= count
        })
    }

    pub fn wait_until_the_journal_holds_the_start_of(&self, part_of_the_command: &str) {
        wait_until(
            &format!("the record of the start of `{part_of_the_command}`"),
            || {
                self.events().iter().any(|event| {
                    matches!(
                        &event.occurrence.kind,
                        EventKind::CheckCommandStarted { command, .. }
                            if command.contains(part_of_the_command)
                    )
                })
            },
        );
    }

    pub fn events_with_attention(&self, count: usize, reason: &str) -> Vec<Event> {
        self.events_when(&format!("attention `{reason}` number {count}"), |events| {
            attentions_raised(events, reason).len() >= count
        })
    }

    pub fn body_text(&self, event: &Event) -> String {
        let body = event.body.as_ref().expect("the event carries no text");
        fs::read_to_string(self.project_directory().join("bodies").join(body.as_str())).unwrap()
    }

    pub fn copy_directory(&self) -> PathBuf {
        let events = self.events_with(1, "copy_created");
        let Some(EventKind::CopyCreated { directory, .. }) = events
            .iter()
            .map(|event| &event.occurrence.kind)
            .find(|kind| matches!(kind, EventKind::CopyCreated { .. }))
        else {
            panic!("no copy was created");
        };
        PathBuf::from(directory)
    }

    pub fn hold_the_first_checkpoint(&self) {
        self.stage
            .write_program("git", GIT_THAT_HOLDS_THE_FIRST_CHECKPOINT);
    }

    pub fn wait_until_the_first_checkpoint_is_held(&self) {
        let checkpoint_is_held = self.root().join("checkpoint-is-held");
        wait_until("the hold of the checkpoint", || checkpoint_is_held.exists());
    }

    pub fn let_the_first_checkpoint_pass(&self) {
        write(&self.root().join("checkpoint-may-pass"), "");
    }

    pub fn stop_daemon(&mut self) -> String {
        self.daemon
            .take()
            .expect("arteld runs")
            .stop()
            .printed_errors
    }

    pub fn suspend_daemon(&self) {
        self.daemon
            .as_ref()
            .expect("arteld runs")
            .send(Signal::STOP);
    }

    pub fn kill_daemon(&mut self) {
        self.daemon
            .take()
            .expect("arteld runs")
            .stop_with(Signal::KILL);
    }

    pub fn wait_until_somebody_kills_the_daemon(&mut self) {
        let exit = self.daemon.take().expect("arteld runs").exit_in_time();
        assert_eq!(exit.status.signal(), Some(Signal::KILL.as_raw()));
    }

    pub fn kill_daemon_and_wait_for_its_agents(&mut self) {
        self.kill_daemon();
        let events = self.events();
        wait_until("the end of the agents of the killed arteld", || {
            events.iter().all(|event| match event.occurrence.kind {
                EventKind::AgentStarted { pid, started_at } => {
                    start_time_of_process(pid) != Some(started_at)
                }
                _ => true,
            })
        });
    }

    pub fn start_daemon_again(&mut self) {
        assert!(self.daemon.is_none(), "arteld runs already");
        self.daemon = Some(self.stage.start_daemon());
    }

    pub fn start_daemon_again_with_only(&mut self, variables: &[(&str, OsString)]) {
        assert!(self.daemon.is_none(), "arteld runs already");
        self.daemon = Some(self.stage.start_daemon_with_only(variables));
    }

    fn project_directory(&self) -> PathBuf {
        self.stage.data_directory().join("projects").join(PROJECT)
    }
}

impl Drop for TaskStage {
    fn drop(&mut self) {
        let Some(daemon) = self.daemon.take() else {
            return;
        };
        if !thread::panicking() {
            daemon.stop();
        }
    }
}

pub fn name_of(event: &Event) -> String {
    serde_json::to_value(&event.occurrence.kind).unwrap()["type"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub fn names_of(events: &[Event]) -> Vec<String> {
    events.iter().map(name_of).collect()
}

pub fn events_named<'events>(events: &'events [Event], kind_name: &str) -> Vec<&'events Event> {
    events
        .iter()
        .filter(|event| name_of(event) == kind_name)
        .collect()
}

pub fn moments_of(events: &[Event], kind_name: &str) -> Vec<Timestamp> {
    events_named(events, kind_name)
        .into_iter()
        .map(|event| event.occurrence.time)
        .collect()
}

pub fn attentions_raised<'events>(events: &'events [Event], reason: &str) -> Vec<&'events Event> {
    events
        .iter()
        .filter(|event| {
            let written = serde_json::to_value(&event.occurrence.kind).unwrap();
            written["type"] == "attention_raised" && written["reason"] == reason
        })
        .collect()
}

pub fn pid_of_the_agent_kept_by(keeper: u32) -> u32 {
    let oldest_child = Command::new("pgrep")
        .args(["-o", "-P", &keeper.to_string()])
        .output()
        .unwrap();
    String::from_utf8(oldest_child.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

pub fn process_is_alive(pid: u32) -> bool {
    let pid = Pid::from_raw(i32::try_from(pid).unwrap()).unwrap();
    test_kill_process(pid).is_ok()
}

pub fn wait_until(awaited: &str, is_reached: impl Fn() -> bool) {
    let waiting_since = Instant::now();
    while !is_reached() {
        assert!(
            waiting_since.elapsed() < LONGEST_WAIT,
            "{awaited} did not happen"
        );
        thread::sleep(PAUSE_BETWEEN_LOOKS);
    }
}

const REPOSITORY_DIRECTORY: &str = "web-repository";

fn described<'names>(
    agents_and_scenarios: &[(&'names str, &'names str)],
) -> Vec<ScriptedAgent<'names>> {
    agents_and_scenarios
        .iter()
        .map(|&(name, scenario)| ScriptedAgent {
            name,
            scenario,
            permission_mode: None,
        })
        .collect()
}

fn state_directory_of(stage: &DaemonStage, agent: &str) -> PathBuf {
    stage.root().join("agent-states").join(agent)
}

fn fake_agent() -> &'static Path {
    static FAKE_AGENT: OnceLock<PathBuf> = OnceLock::new();
    FAKE_AGENT.get_or_init(|| workspace_binary("artel-fake-agent", "artel-fake-agent").unwrap())
}

fn scenario_file(scenario: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../artel-fake-agent/scenarios")
        .join(format!("{scenario}.toml"))
}
