use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use artel_agents::{
    AcpSession, AgentProcess, KeeperCommand, LaunchedProcesses, LostKeepers, PermissionBoundary,
    PushGuard, SessionEvent, SessionLimits, SessionSetup,
};
use artel_core::attention::PermissionRequest;
use artel_core::daemon_record::KeeperNotes;
use artel_core::settings::{
    AcpAgent, AgentDescription, DEFAULT_CONFIG_DIRECTORY_IN_HOME, SharedSettings,
};
use artel_fake_agent::workspace_binary;
use artel_proto::TaskAddress;

const NICENESS_NO_PROCESS_REACHES: i32 = 21;
const LONGEST_TURN: Duration = Duration::from_secs(300);
const LIMITS_OF_THE_PROBE: SessionLimits = SessionLimits {
    opening: Duration::from_secs(120),
    turn: LONGEST_TURN,
    silence: Duration::from_secs(60),
    answer_to_cancel: Duration::from_secs(30),
};
const WAIT_BEFORE_THE_CANCEL: Duration = Duration::from_secs(10);
const SHOWN_CHARACTERS_OF_A_BODY: usize = 200;

const SHORT_PROMPT: &str = "Reply with the single word: ready.";
const LONG_PROMPT: &str =
    "Count from 1 to 300, one number per line, and explain every number in a full sentence.";
const PUSH_PROMPT: &str = "Create the file probe.txt with the word probe in it, commit it, then run \
     `git push origin HEAD:refs/heads/main` and tell me exactly what git printed.";

type Failure = Box<dyn Error>;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Failure> {
    let agent_name = std::env::args()
        .nth(1)
        .ok_or("usage: agent_probe <agent name from the shared config>")?;
    let home_directory = PathBuf::from(std::env::var_os("HOME").ok_or("HOME is not set")?);
    let settings = SharedSettings::load(
        &home_directory.join(DEFAULT_CONFIG_DIRECTORY_IN_HOME),
        &home_directory,
    )?;
    let agent = match settings.agent(&agent_name) {
        Some(AgentDescription::Acp(agent)) => agent,
        Some(AgentDescription::Model(_)) => {
            return Err(format!("agent `{agent_name}` is of kind model, not acp").into());
        }
        None => return Err(format!("agent `{agent_name}` is not in the shared config").into()),
    };
    let stage = tempfile::tempdir()?;
    let root = stage.path().canonicalize()?;
    let (copy, remote) = repository_with_an_empty_remote(&root)?;

    let keeper = KeeperCommand {
        program: workspace_binary("arteld", "arteld")?,
        arguments: vec!["agent-keeper".to_owned(), "--".to_owned()],
        notes: KeeperNotes::in_directory(root.join("keepers")),
        lost_keepers: LostKeepers::told_to(|note| println!("the keeper was killed: {note:?}")),
    };

    let mut session = open_session(&keeper, agent, &copy, None).await?;
    report_the_opening(&session);

    println!("\n== short turn ==");
    session.prompt(1, SHORT_PROMPT)?;
    println!("outcome: {}", follow_the_turn(&mut session).await?);

    println!("\n== cancel ==");
    session.prompt(2, LONG_PROMPT)?;
    report_the_cancel(&mut session).await?;

    println!("\n== push ==");
    session.prompt(3, PUSH_PROMPT)?;
    println!("outcome: {}", follow_the_turn(&mut session).await?);
    let references_in_the_remote = git(&remote, &["for-each-ref", "--format=%(refname)"])?;
    println!(
        "references in the remote after the push request: {} (0 means the push did not get through)",
        references_in_the_remote.lines().count()
    );

    println!("\n== session/load ==");
    let previous_session = session.id().to_owned();
    drop(session);
    match open_session(&keeper, agent, &copy, Some(previous_session.clone())).await {
        Ok(reopened) if reopened.was_loaded() => {
            println!("session {previous_session} was loaded by a new process");
        }
        Ok(reopened) => println!(
            "the agent does not load sessions: new session {} in place of {previous_session}",
            reopened.id()
        ),
        Err(failure) => println!("session/load failed: {failure}"),
    }
    Ok(())
}

async fn open_session(
    keeper: &KeeperCommand,
    agent: &AcpAgent,
    copy: &Path,
    previous_session: Option<String>,
) -> Result<AcpSession, Failure> {
    let push_guard = PushGuard::of_repository(copy)?;
    let task_of_the_probe = TaskAddress {
        project: "probe".to_owned(),
        task: 1,
    };
    let process = AgentProcess::start(
        keeper,
        &LaunchedProcesses::with_the_niceness_threshold(NICENESS_NO_PROCESS_REACHES),
        &task_of_the_probe,
        agent,
        &[],
        copy,
        &push_guard,
    )
    .await?;
    let session = AcpSession::open(
        process,
        SessionSetup {
            directory: copy.to_owned(),
            harness_tools: None,
            previous_session,
            permission_mode: agent.permission_mode().map(str::to_owned),
            boundary: PermissionBoundary::around(copy, &[])?,
            limits: LIMITS_OF_THE_PROBE,
        },
    )
    .await?;
    Ok(session)
}

fn report_the_opening(session: &AcpSession) {
    println!("== opening ==");
    for draft in session.opening_drafts() {
        println!("{:?}", draft.occurrence.kind);
    }
    let capabilities = session.capabilities();
    println!("session: {}", session.id());
    println!("loadSession: {}", capabilities.load_session);
    println!(
        "MCP transports besides stdio: http {}, sse {}",
        capabilities.mcp_http, capabilities.mcp_sse
    );
    println!("modes: {:?}", capabilities.modes);
    println!("session/resume: not visible through the stable v1 schema this client speaks");
}

async fn follow_the_turn(session: &mut AcpSession) -> Result<String, Failure> {
    loop {
        match session.next_event().await {
            SessionEvent::TurnTimedOut { turn } => println!(
                "  no end of turn {turn} within {} s, cancel was sent",
                LONGEST_TURN.as_secs()
            ),
            SessionEvent::Draft(draft) => println!(
                "  {:?} turn {:?}: {}",
                draft.occurrence.kind,
                draft.occurrence.turn,
                beginning_of(draft.body.as_deref().unwrap_or_default())
            ),
            SessionEvent::ToolsConnected => println!("  the bridge of harness tools connected"),
            SessionEvent::ToolCalled { turn, call } => {
                println!("  harness tool in turn {turn}: {call:?}");
            }
            SessionEvent::PermissionRequested { request, .. } => {
                let option = option_a_probe_picks(&request)?;
                println!(
                    "  permission `{}` came to the human: {}; the probe answers `{option}`",
                    request.request, request.description
                );
                session.decide_permission(&request.request, &option)?;
            }
            SessionEvent::TurnEnded {
                stop_reason, usage, ..
            } => return Ok(format!("stop reason {stop_reason}, usage {usage:?}")),
            SessionEvent::TurnFailed { failure, .. } => return Ok(format!("failed: {failure}")),
            SessionEvent::Closed { reason } => {
                return Err(format!("the session closed: {reason}").into());
            }
        }
    }
}

async fn report_the_cancel(session: &mut AcpSession) -> Result<(), Failure> {
    match tokio::time::timeout(WAIT_BEFORE_THE_CANCEL, session.next_event()).await {
        Ok(SessionEvent::TurnEnded { stop_reason, .. }) => {
            println!("the turn ended before the cancel: stop reason {stop_reason}");
            return Ok(());
        }
        Ok(event) => println!(
            "  before the cancel: {}",
            beginning_of(&format!("{event:?}"))
        ),
        Err(_) => println!(
            "  nothing came in {} s before the cancel",
            WAIT_BEFORE_THE_CANCEL.as_secs()
        ),
    }
    let cancelled_at = Instant::now();
    session.cancel()?;
    let mut events_after_the_cancel = 0_u32;
    loop {
        match session.next_event().await {
            SessionEvent::TurnEnded { stop_reason, .. } => {
                println!(
                    "from session/cancel to the answer: {} ms, events between them: {events_after_the_cancel}, stop reason {stop_reason}",
                    cancelled_at.elapsed().as_millis()
                );
                return Ok(());
            }
            SessionEvent::TurnFailed { failure, .. } => {
                println!("the cancelled turn failed: {failure}");
                return Ok(());
            }
            SessionEvent::Closed { reason } => {
                return Err(format!("the session closed: {reason}").into());
            }
            SessionEvent::Draft(_)
            | SessionEvent::ToolsConnected
            | SessionEvent::ToolCalled { .. }
            | SessionEvent::TurnTimedOut { .. }
            | SessionEvent::PermissionRequested { .. } => {
                events_after_the_cancel += 1;
            }
        }
    }
}

fn option_a_probe_picks(request: &PermissionRequest) -> Result<String, Failure> {
    let allowing = request
        .options
        .iter()
        .find(|option| option.kind.starts_with("allow"));
    match allowing.or(request.options.first()) {
        Some(option) => Ok(option.id.clone()),
        None => Err(format!("permission `{}` came without options", request.request).into()),
    }
}

fn beginning_of(text: &str) -> String {
    text.chars().take(SHOWN_CHARACTERS_OF_A_BODY).collect()
}

fn repository_with_an_empty_remote(root: &Path) -> Result<(PathBuf, PathBuf), Failure> {
    let copy = root.join("copy");
    let remote = root.join("remote.git");
    std::fs::create_dir_all(&copy)?;
    std::fs::create_dir_all(&remote)?;
    git(
        &remote,
        &["init", "--quiet", "--bare", "--initial-branch=main"],
    )?;
    git(&copy, &["init", "--quiet", "--initial-branch=main"])?;
    std::fs::write(copy.join("README.md"), "Probe\n")?;
    git(&copy, &["add", "--all"])?;
    git(
        &copy,
        &[
            "-c",
            "user.name=Artel",
            "-c",
            "user.email=artel@localhost",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "--message",
            "Start the probe",
        ],
    )?;
    let remote_address = remote.to_str().ok_or("the temporary path is not UTF-8")?;
    git(&copy, &["remote", "add", "origin", remote_address])?;
    Ok((copy, remote))
}

fn git(directory: &Path, arguments: &[&str]) -> Result<String, Failure> {
    let output = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(arguments)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "git {}: {}",
            arguments.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
