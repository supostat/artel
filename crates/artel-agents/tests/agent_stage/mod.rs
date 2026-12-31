#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use artel_agents::{
    AcpSession, AgentProcess, AgentProcessError, KeeperCommand, LaunchFailure, LaunchedProcesses,
    LostKeepers, PermissionBoundary, PushGuard, SessionError, SessionEvent, SessionLimits,
    SessionSetup,
};
use artel_core::daemon_record::{DaemonRecord, KeeperNote, KeeperNotes};
use artel_core::data_directory::DataDirectory;
use artel_core::journal::Journal;
use artel_core::settings::{AcpAgent, AgentDescription, SharedSettings};
use artel_fake_agent::{ScenarioState, workspace_binary};
use artel_proto::{EventKind, TaskAddress};
use jiff::Timestamp;
use tempfile::TempDir;

pub const SCRIPTED_AGENT: &str = "scripted";

const LONGEST_WAIT_FOR_AN_EVENT: Duration = Duration::from_secs(60);

pub const NICENESS_NO_PROCESS_REACHES: i32 = 21;

pub const ARGUMENTS_BEFORE_THE_NOTE: [&str; 2] = ["agent-keeper", "--"];

pub const LIMITS_NO_TURN_REACHES: SessionLimits = SessionLimits {
    opening: Duration::from_secs(600),
    turn: Duration::from_secs(600),
    silence: Duration::from_secs(600),
    answer_to_cancel: Duration::from_secs(600),
};

pub type Told = (Option<u64>, EventKind, Option<String>);

pub struct AgentStage {
    pub launched_processes: LaunchedProcesses,
    lost_keepers: Arc<Mutex<Vec<KeeperNote>>>,
    temporary_directory: TempDir,
}

impl AgentStage {
    pub fn new() -> Self {
        let stage = Self {
            launched_processes: LaunchedProcesses::with_the_niceness_threshold(
                NICENESS_NO_PROCESS_REACHES,
            ),
            lost_keepers: Arc::default(),
            temporary_directory: tempfile::tempdir().unwrap(),
        };
        let copy = stage.copy();
        fs::create_dir_all(&copy).unwrap();
        git(&copy, &["init", "--quiet", "--initial-branch=main"]);
        write(&copy.join("README.md"), "Demo\n");
        git(&copy, &["add", "--all"]);
        git(
            &copy,
            &["commit", "--quiet", "--message", "Start the project"],
        );
        stage
    }

    pub fn root(&self) -> PathBuf {
        self.temporary_directory.path().canonicalize().unwrap()
    }

    pub fn copy(&self) -> PathBuf {
        self.root().join("copy")
    }

    pub fn state_of(&self, agent: &str) -> ScenarioState {
        ScenarioState::open(&self.state_directory_of(agent)).unwrap()
    }

    pub fn description_of(&self, agent: &str, scenario: &str) -> String {
        format!(
            "[agents.{agent}]\nkind = \"acp\"\ncommand = [{:?}, \"--scenario\", {:?}, \"--state\", {:?}]\nenv = [\"PATH\"]\n",
            fake_agent(),
            scenario_file(scenario),
            self.state_directory_of(agent),
        )
    }

    pub fn settings(&self, shared_config: &str) -> SharedSettings {
        let config_directory = self.root().join("config");
        write(&config_directory.join("config.toml"), shared_config);
        SharedSettings::load(&config_directory, &self.root().join("home")).unwrap()
    }

    pub fn agent_playing(&self, scenario: &str) -> AcpAgent {
        let settings = self.settings(&self.description_of(SCRIPTED_AGENT, scenario));
        acp_agent(&settings, SCRIPTED_AGENT)
    }

    pub fn agent_started_by_shell(&self, script: &str) -> AcpAgent {
        let settings = self.settings(&format!(
            "[agents.{SCRIPTED_AGENT}]\nkind = \"acp\"\ncommand = [\"sh\", \"-c\", {script:?}]\nenv = [\"PATH\"]\n"
        ));
        acp_agent(&settings, SCRIPTED_AGENT)
    }

    pub fn shell_command_playing(&self, scenario: &str) -> String {
        format!(
            "'{}' --scenario '{}' --state '{}'",
            fake_agent().display(),
            scenario_file(scenario).display(),
            self.state_directory_of(SCRIPTED_AGENT).display(),
        )
    }

    pub fn setup(&self) -> SessionSetup {
        SessionSetup {
            directory: self.copy(),
            harness_tools: None,
            previous_session: None,
            permission_mode: None,
            boundary: PermissionBoundary::around(&self.copy(), &[]).unwrap(),
            limits: LIMITS_NO_TURN_REACHES,
        }
    }

    pub async fn open(&self, agent: &AcpAgent, setup: SessionSetup) -> AcpSession {
        self.try_to_open(agent, setup).await.unwrap()
    }

    pub async fn try_to_open(
        &self,
        agent: &AcpAgent,
        setup: SessionSetup,
    ) -> Result<AcpSession, SessionError> {
        let process = self.start(agent).await.unwrap();
        AcpSession::open(process, setup).await
    }

    pub async fn launch(&self, agent: &AcpAgent) -> Result<AcpSession, LaunchFailure> {
        let process = self.start(agent).await?;
        Ok(AcpSession::open(process, self.setup()).await?)
    }

    pub fn keeper_notes(&self) -> KeeperNotes {
        KeeperNotes::in_directory(self.root().join("keepers"))
    }

    pub fn lost_keepers(&self) -> Vec<KeeperNote> {
        self.lost_keepers.lock().unwrap().clone()
    }

    pub fn keeper(&self) -> KeeperCommand {
        let lost_keepers = Arc::clone(&self.lost_keepers);
        KeeperCommand {
            program: arteld(),
            arguments: ARGUMENTS_BEFORE_THE_NOTE.map(str::to_owned).to_vec(),
            notes: self.keeper_notes(),
            lost_keepers: LostKeepers::told_to(move |note| lost_keepers.lock().unwrap().push(note)),
        }
    }

    pub fn keeper_that_leaves_its_agent(&self) -> KeeperCommand {
        KeeperCommand {
            program: PathBuf::from("sh"),
            arguments: ["-c", "shift 3; exec 3<&0; \"$@\" <&3 3<&- &", "keeper"]
                .map(str::to_owned)
                .to_vec(),
            ..self.keeper()
        }
    }

    pub async fn start(&self, agent: &AcpAgent) -> Result<AgentProcess, AgentProcessError> {
        self.start_kept_by(&self.keeper(), agent).await
    }

    pub async fn start_kept_by(
        &self,
        keeper: &KeeperCommand,
        agent: &AcpAgent,
    ) -> Result<AgentProcess, AgentProcessError> {
        AgentProcess::start(
            keeper,
            &self.launched_processes,
            &task_of_the_stage(),
            agent,
            &[],
            &self.copy(),
            &PushGuard::of_repository(&self.copy()).unwrap(),
        )
        .await
    }

    pub fn journal(&self) -> Journal {
        let data_directory = DataDirectory::initialize(self.root().join("data")).unwrap();
        let project_directory = data_directory.project_directory("demo").unwrap();
        let daemon_record =
            DaemonRecord::read(&self.root().join("config"), &self.root().join("home")).unwrap();
        Journal::begin(&project_directory, &daemon_record, Timestamp::now()).unwrap()
    }

    fn state_directory_of(&self, agent: &str) -> PathBuf {
        self.root().join("state").join(agent)
    }
}

pub fn task_of_the_stage() -> TaskAddress {
    TaskAddress {
        project: "demo".to_owned(),
        task: 1,
    }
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

pub fn pid_of_the_keeper(session: &AcpSession) -> u32 {
    match session
        .opening_drafts()
        .first()
        .map(|draft| &draft.occurrence.kind)
    {
        Some(EventKind::AgentStarted { pid, .. }) => *pid,
        another => panic!("the session does not report the start of its agent: {another:?}"),
    }
}

pub fn acp_agent(settings: &SharedSettings, name: &str) -> AcpAgent {
    match settings.agent(name) {
        Some(AgentDescription::Acp(agent)) => agent.clone(),
        another => panic!("agent `{name}` is not of kind acp: {another:?}"),
    }
}

pub async fn next_event(session: &mut AcpSession) -> SessionEvent {
    tokio::time::timeout(LONGEST_WAIT_FOR_AN_EVENT, session.next_event())
        .await
        .expect("an event of the session in time")
}

pub async fn next_draft(session: &mut AcpSession) -> Told {
    match next_event(session).await {
        SessionEvent::Draft(draft) => (draft.occurrence.turn, draft.occurrence.kind, draft.body),
        another => panic!("expected a draft, got {another:?}"),
    }
}

pub async fn rest_of_the_turn(session: &mut AcpSession) -> Vec<SessionEvent> {
    let mut events = Vec::new();
    loop {
        let event = next_event(session).await;
        let ends_the_turn = !matches!(
            event,
            SessionEvent::Draft(_) | SessionEvent::PermissionRequested { .. }
        );
        events.push(event);
        if ends_the_turn {
            return events;
        }
    }
}

pub fn drafts_told_in(events: &[SessionEvent]) -> Vec<Told> {
    events
        .iter()
        .filter_map(|event| match event {
            SessionEvent::Draft(draft) => Some((
                draft.occurrence.turn,
                draft.occurrence.kind.clone(),
                draft.body.clone(),
            )),
            _ => None,
        })
        .collect()
}

pub fn message(turn: u64, text: &str) -> Told {
    (Some(turn), EventKind::AgentMessage, Some(text.to_owned()))
}

pub fn ended(turn: u64, stop_reason: &str) -> SessionEvent {
    SessionEvent::TurnEnded {
        turn,
        stop_reason: stop_reason.to_owned(),
        usage: None,
    }
}

pub fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(arguments)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Demo Author")
        .env("GIT_AUTHOR_EMAIL", "author@example.com")
        .env("GIT_COMMITTER_NAME", "Demo Author")
        .env("GIT_COMMITTER_EMAIL", "author@example.com")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .trim_end()
        .to_owned()
}

pub fn write(file: &Path, contents: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, contents).unwrap();
}

pub fn arteld() -> PathBuf {
    static ARTELD: OnceLock<PathBuf> = OnceLock::new();
    ARTELD
        .get_or_init(|| workspace_binary("arteld", "arteld").unwrap())
        .clone()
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
