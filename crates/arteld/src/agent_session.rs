use std::thread::{self, JoinHandle};

use artel_agents::{
    AcpSession, AgentProcess, AgentRouter, Engagement, LaunchFailure, PermissionBoundary,
    PushGuard, RouterError, SessionEvent, SessionSetup,
};
use artel_core::settings::AcpAgent;
use artel_proto::TaskAddress;
use tokio::runtime::Builder;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::session_command::SessionCommand;
use crate::session_engagement::{EngagedSession, SessionEngagement};
use crate::session_request::SessionRequest;
use crate::work_report::{WorkNews, WorkReport};

pub struct AgentSession {
    pub serial: u64,
    pub agent: String,
    pub model: Option<String>,
    pub session: String,
    pub briefing_is_due: bool,
    pub open_turn: Option<u64>,
    pub has_taken_a_turn: bool,
    pub turn_asked_to_cancel: Option<u64>,
    commands: Option<UnboundedSender<SessionCommand>>,
    thread_of_the_session: Option<JoinHandle<()>>,
}

enum Launched {
    LiveSession,
    Opened(Box<AcpSession>),
}

struct Reporter {
    task: TaskAddress,
    session: u64,
    reports: UnboundedSender<WorkReport>,
}

impl AgentSession {
    pub fn opened(
        serial: u64,
        agent: &AcpAgent,
        session: String,
        continues_an_earlier_conversation: bool,
        commands: UnboundedSender<SessionCommand>,
        thread_of_the_session: JoinHandle<()>,
    ) -> Self {
        Self {
            serial,
            agent: agent.name().to_owned(),
            model: agent.model().map(str::to_owned),
            session,
            briefing_is_due: !continues_an_earlier_conversation,
            open_turn: None,
            has_taken_a_turn: false,
            turn_asked_to_cancel: None,
            commands: Some(commands),
            thread_of_the_session: Some(thread_of_the_session),
        }
    }

    pub fn is_reached(&self, command: SessionCommand) -> bool {
        self.commands
            .as_ref()
            .is_some_and(|commands| commands.send(command).is_ok())
    }
}

impl Drop for AgentSession {
    fn drop(&mut self) {
        drop(self.commands.take());
        if let Some(thread_of_the_session) = self.thread_of_the_session.take() {
            let _a_panicked_thread_has_ended_too = thread_of_the_session.join();
        }
    }
}

impl Reporter {
    fn report(&self, news: WorkNews) -> bool {
        self.reports
            .send(WorkReport {
                task: self.task.clone(),
                news,
            })
            .is_ok()
    }

    fn report_engagement(&self, engagement: SessionEngagement) -> bool {
        self.report(WorkNews::SessionEngaged {
            session: self.session,
            engagement,
        })
    }

    fn report_event(&self, event: SessionEvent) -> bool {
        self.report(WorkNews::FromSession {
            session: self.session,
            event,
        })
    }
}

pub fn engage_and_serve_on_its_own_thread(
    request: SessionRequest,
    task: TaskAddress,
    serial: u64,
    commands: UnboundedReceiver<SessionCommand>,
    reports: UnboundedSender<WorkReport>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let reporter = Reporter {
            task,
            session: serial,
            reports,
        };
        match Builder::new_current_thread().enable_all().build() {
            Ok(runtime_of_the_session) => {
                runtime_of_the_session.block_on(engage_and_serve(&request, commands, &reporter));
            }
            Err(failure) => {
                reporter.report_engagement(SessionEngagement {
                    rejections: Vec::new(),
                    engaged: Err(format!("the session got no runtime to work in: {failure}")),
                });
            }
        }
    })
}

async fn engage_and_serve(
    request: &SessionRequest,
    commands: UnboundedReceiver<SessionCommand>,
    reporter: &Reporter,
) {
    let (engagement, opened_session) = engage(request, &reporter.task).await;
    if reporter.report_engagement(engagement)
        && let Some(session) = opened_session
    {
        serve(*session, commands, reporter).await;
    }
}

async fn engage(
    request: &SessionRequest,
    task: &TaskAddress,
) -> (SessionEngagement, Option<Box<AcpSession>>) {
    let not_engaged = |reason: String| {
        (
            SessionEngagement {
                rejections: Vec::new(),
                engaged: Err(reason),
            },
            None,
        )
    };
    let boundary = match PermissionBoundary::around(&request.copy_directory, &request.share_targets)
    {
        Ok(boundary) => boundary,
        Err(failure) => {
            return not_engaged(format!(
                "the permission boundary of {} could not be drawn: {failure}",
                request.copy_directory.display()
            ));
        }
    };
    let push_guard = match PushGuard::of_repository(&request.copy_directory) {
        Ok(push_guard) => push_guard,
        Err(failure) => return not_engaged(failure.to_string()),
    };
    let setup = SessionSetup {
        directory: request.copy_directory.clone(),
        harness_tools: Some(request.harness_tools.clone()),
        previous_session: None,
        permission_mode: None,
        boundary,
        limits: request.limits,
    };
    let launch = async |agent: &AcpAgent| -> Result<Launched, LaunchFailure> {
        if request.agent_of_the_live_session.as_deref() == Some(agent.name()) {
            return Ok(Launched::LiveSession);
        }
        let process = AgentProcess::start(
            &request.keeper,
            &request.launched_processes,
            task,
            agent,
            &request.variables_named_by_the_project,
            &request.copy_directory,
            &push_guard,
        )
        .await?;
        let session_of_this_agent_to_continue = request
            .last_session_of_the_task
            .as_ref()
            .filter(|last_session| last_session.agent == agent.name())
            .map(|last_session| last_session.session.clone());
        let session = AcpSession::open(
            process,
            SessionSetup {
                previous_session: session_of_this_agent_to_continue,
                permission_mode: agent.permission_mode().map(str::to_owned),
                ..setup.clone()
            },
        )
        .await?;
        Ok(Launched::Opened(Box::new(session)))
    };
    match AgentRouter::new(&request.roles)
        .engage(&request.role, &request.casting, launch)
        .await
    {
        Ok(Engagement {
            agent,
            engaged: Launched::LiveSession,
            rejections,
        }) => (
            SessionEngagement {
                rejections,
                engaged: Ok(EngagedSession::KeptFromTheEarlierStep { agent }),
            },
            None,
        ),
        Ok(Engagement {
            agent,
            engaged: Launched::Opened(session),
            rejections,
        }) => (
            SessionEngagement {
                rejections,
                engaged: Ok(EngagedSession::Opened {
                    agent,
                    session: session.id().to_owned(),
                    opening_drafts: session.opening_drafts().to_vec(),
                    continues_an_earlier_conversation: session.was_loaded(),
                }),
            },
            Some(session),
        ),
        Err(RouterError::NoAgentEngaged { role, rejections }) => (
            SessionEngagement {
                rejections,
                engaged: Err(format!("no agent of role `{role}` could be engaged")),
            },
            None,
        ),
        Err(unknown_role @ RouterError::UnknownRole { .. }) => {
            not_engaged(unknown_role.to_string())
        }
    }
}

async fn serve(
    mut session: AcpSession,
    mut commands: UnboundedReceiver<SessionCommand>,
    reporter: &Reporter,
) {
    loop {
        tokio::select! {
            command = commands.recv() => match command {
                None => return,
                Some(SessionCommand::Prompt { turn, text, limits }) => {
                    session.limit_the_next_turns(limits);
                    if let Err(failure) = session.prompt(turn, &text) {
                        let failed = SessionEvent::TurnFailed {
                            turn,
                            failure: failure.to_string(),
                            provider_failure: None,
                        };
                        if !reporter.report_event(failed) {
                            return;
                        }
                    }
                }
                Some(SessionCommand::Cancel) => {
                    let _a_closed_connection_fails_the_turn_by_itself = session.cancel();
                }
                Some(SessionCommand::DecidePermission { request, option }) => {
                    let _a_closed_request_was_answered_by_the_end_of_its_turn =
                        session.decide_permission(&request, &option);
                }
            },
            event = session.next_event() => {
                let closes_the_session = matches!(event, SessionEvent::Closed { .. });
                if !reporter.report_event(event) || closes_the_session {
                    return;
                }
            }
        }
    }
}
