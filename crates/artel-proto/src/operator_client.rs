use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use serde::de::DeserializeOwned;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};

use crate::{
    AnsweredAttention, AttentionAnswer, AttentionSubject, CheckedProject, ChosenAnswer,
    ClientError, DaemonFrame, DaemonGreeting, EventFeed, EventsSubscribe, Hello, ListedAgent,
    ListedAttention, ListedCopy, ListedGateTally, ListedMessage, ListedProject, ListedTask,
    MessageDelivery, Operation, PROTOCOL_VERSION, ProjectAdd, QueueEdit, QueueRemove,
    ReadinessReport, Request, Response, Restoration, RestorePoint, ReviewRemark,
    RunningReadinessCheck, SessionSend, SessionSetMode, ShownTask, StatsGates, StepMode,
    Subscription, TaskAddress, TaskChangeSteps, TaskCreate, TaskList, TaskReopen, TaskRestore,
    TaskReturnToStep, WorktreeList, WorktreeRemove,
};

pub struct OperatorClient {
    lines_of_the_daemon: Lines<BufReader<OwnedReadHalf>>,
    to_the_daemon: OwnedWriteHalf,
    last_request_id: u64,
}

impl OperatorClient {
    pub async fn connect(socket: &Path) -> Result<Self, ClientError> {
        let stream = UnixStream::connect(socket)
            .await
            .map_err(|source| match source.kind() {
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => {
                    ClientError::DaemonNotRunning {
                        socket: socket.to_owned(),
                    }
                }
                _ => ClientError::Io(source),
            })?;
        let (from_the_daemon, to_the_daemon) = stream.into_split();
        let mut client = Self {
            lines_of_the_daemon: BufReader::new(from_the_daemon).lines(),
            to_the_daemon,
            last_request_id: 0,
        };
        let _greeting: DaemonGreeting = client
            .call(Operation::Hello(Hello {
                protocol_version: PROTOCOL_VERSION,
            }))
            .await?;
        Ok(client)
    }

    pub async fn add_project(
        &mut self,
        name: &str,
        path: &Path,
    ) -> Result<ListedProject, ClientError> {
        self.call(Operation::ProjectAdd(ProjectAdd {
            name: name.to_owned(),
            path: path.to_owned(),
        }))
        .await
    }

    pub async fn list_projects(&mut self) -> Result<Vec<ListedProject>, ClientError> {
        self.call(Operation::ProjectList).await
    }

    pub async fn check_project(
        &mut self,
        project: &str,
    ) -> Result<RunningReadinessCheck, ClientError> {
        self.call(Operation::ProjectCheck(CheckedProject {
            project: project.to_owned(),
        }))
        .await
    }

    pub async fn stop_project_check(
        &mut self,
        project: &str,
    ) -> Result<RunningReadinessCheck, ClientError> {
        self.call(Operation::ProjectCheckStop(CheckedProject {
            project: project.to_owned(),
        }))
        .await
    }

    pub async fn project_readiness(
        &mut self,
        project: &str,
    ) -> Result<ReadinessReport, ClientError> {
        self.call(Operation::ProjectReadiness(CheckedProject {
            project: project.to_owned(),
        }))
        .await
    }

    pub async fn list_agents(&mut self) -> Result<Vec<ListedAgent>, ClientError> {
        self.call(Operation::AgentList).await
    }

    pub async fn create_task(
        &mut self,
        project: &str,
        workflow: &str,
        title: &str,
        existing_branch: Option<&str>,
    ) -> Result<ListedTask, ClientError> {
        self.call(Operation::TaskCreate(TaskCreate {
            project: project.to_owned(),
            workflow: workflow.to_owned(),
            title: title.to_owned(),
            branch: existing_branch.map(str::to_owned),
        }))
        .await
    }

    pub async fn reopen_task(
        &mut self,
        task: &TaskAddress,
        workflow: Option<&str>,
        discard_changes: bool,
    ) -> Result<ListedTask, ClientError> {
        self.call(Operation::TaskReopen(TaskReopen {
            project: task.project.clone(),
            task: task.task,
            workflow: workflow.map(str::to_owned),
            discard_changes,
        }))
        .await
    }

    pub async fn list_tasks(
        &mut self,
        only_project: Option<String>,
    ) -> Result<Vec<ListedTask>, ClientError> {
        self.call(Operation::TaskList(TaskList { only_project }))
            .await
    }

    pub async fn show_task(&mut self, task: &TaskAddress) -> Result<ShownTask, ClientError> {
        self.call(Operation::TaskShow(task.clone())).await
    }

    pub async fn stop_task(&mut self, task: &TaskAddress) -> Result<ListedTask, ClientError> {
        self.call(Operation::TaskStop(task.clone())).await
    }

    pub async fn abandon_task(&mut self, task: &TaskAddress) -> Result<ListedTask, ClientError> {
        self.call(Operation::TaskAbandon(task.clone())).await
    }

    pub async fn signal_ready(&mut self, task: &TaskAddress) -> Result<ListedTask, ClientError> {
        self.call(Operation::TaskSignalReady(task.clone())).await
    }

    pub async fn skip_step(&mut self, task: &TaskAddress) -> Result<ListedTask, ClientError> {
        self.call(Operation::TaskSkipStep(task.clone())).await
    }

    pub async fn return_to_step(
        &mut self,
        task: &TaskAddress,
        step: &str,
        remark: Option<&str>,
    ) -> Result<ListedTask, ClientError> {
        self.call(Operation::TaskReturnToStep(TaskReturnToStep {
            project: task.project.clone(),
            task: task.task,
            step: step.to_owned(),
            remark: remark.map(str::to_owned),
        }))
        .await
    }

    pub async fn pause_task(&mut self, task: &TaskAddress) -> Result<ListedTask, ClientError> {
        self.call(Operation::TaskPause(task.clone())).await
    }

    pub async fn resume_task(&mut self, task: &TaskAddress) -> Result<ListedTask, ClientError> {
        self.call(Operation::TaskResume(task.clone())).await
    }

    pub async fn print_steps(&mut self, task: &TaskAddress) -> Result<String, ClientError> {
        self.call(Operation::TaskSteps(task.clone())).await
    }

    pub async fn change_steps(
        &mut self,
        task: &TaskAddress,
        file: &Path,
        plan: &str,
    ) -> Result<ListedTask, ClientError> {
        self.call(Operation::TaskChangeSteps(TaskChangeSteps {
            project: task.project.clone(),
            task: task.task,
            file: file.to_owned(),
            plan: plan.to_owned(),
        }))
        .await
    }

    pub async fn restore_task(
        &mut self,
        task: &TaskAddress,
        to: RestorePoint,
    ) -> Result<Restoration, ClientError> {
        self.call(Operation::TaskRestore(TaskRestore {
            project: task.project.clone(),
            task: task.task,
            to,
        }))
        .await
    }

    pub async fn send_message(
        &mut self,
        task: &TaskAddress,
        text: &str,
        delivery: MessageDelivery,
    ) -> Result<ListedMessage, ClientError> {
        self.call(Operation::SessionSend(SessionSend {
            project: task.project.clone(),
            task: task.task,
            text: text.to_owned(),
            delivery,
        }))
        .await
    }

    pub async fn set_mode(
        &mut self,
        task: &TaskAddress,
        mode: StepMode,
    ) -> Result<ListedTask, ClientError> {
        self.call(Operation::SessionSetMode(SessionSetMode {
            project: task.project.clone(),
            task: task.task,
            mode,
        }))
        .await
    }

    pub async fn list_queue(
        &mut self,
        task: &TaskAddress,
    ) -> Result<Vec<ListedMessage>, ClientError> {
        self.call(Operation::QueueList(task.clone())).await
    }

    pub async fn edit_message(
        &mut self,
        task: &TaskAddress,
        message: u64,
        text: &str,
    ) -> Result<Vec<ListedMessage>, ClientError> {
        self.call(Operation::QueueEdit(QueueEdit {
            project: task.project.clone(),
            task: task.task,
            message,
            text: text.to_owned(),
        }))
        .await
    }

    pub async fn remove_message(
        &mut self,
        task: &TaskAddress,
        message: u64,
    ) -> Result<Vec<ListedMessage>, ClientError> {
        self.call(Operation::QueueRemove(QueueRemove {
            project: task.project.clone(),
            task: task.task,
            message,
        }))
        .await
    }

    pub async fn gate_statistics(
        &mut self,
        only_project: Option<String>,
    ) -> Result<Vec<ListedGateTally>, ClientError> {
        self.call(Operation::StatsGates(StatsGates { only_project }))
            .await
    }

    pub async fn list_copies(&mut self, project: &str) -> Result<Vec<ListedCopy>, ClientError> {
        self.call(Operation::WorktreeList(WorktreeList {
            project: project.to_owned(),
        }))
        .await
    }

    pub async fn remove_copy(
        &mut self,
        task: &TaskAddress,
        discard_uncommitted_changes: bool,
    ) -> Result<ListedCopy, ClientError> {
        self.call(Operation::WorktreeRemove(WorktreeRemove {
            project: task.project.clone(),
            task: task.task,
            discard_uncommitted_changes,
        }))
        .await
    }

    pub async fn list_attention(&mut self) -> Result<Vec<ListedAttention>, ClientError> {
        self.call(Operation::AttentionList).await
    }

    pub async fn answer_attention(
        &mut self,
        subject: impl Into<AttentionSubject>,
        attention: u64,
        answer: ChosenAnswer,
    ) -> Result<AnsweredAttention, ClientError> {
        self.call(Operation::AttentionAnswer(AttentionAnswer {
            subject: subject.into(),
            attention,
            answer,
        }))
        .await
    }

    pub async fn add_remark(&mut self, remark: ReviewRemark) -> Result<ListedTask, ClientError> {
        self.call(Operation::ReviewRemark(remark)).await
    }

    pub async fn approve_step(&mut self, task: &TaskAddress) -> Result<ListedTask, ClientError> {
        self.call(Operation::ReviewApprove(task.clone())).await
    }

    pub async fn reject_step(&mut self, task: &TaskAddress) -> Result<ListedTask, ClientError> {
        self.call(Operation::ReviewReject(task.clone())).await
    }

    pub async fn subscribe(
        mut self,
        only_project: Option<String>,
        last_seen_sequence_numbers: BTreeMap<String, u64>,
    ) -> Result<EventFeed, ClientError> {
        let subscription: Subscription = self
            .call(Operation::EventsSubscribe(EventsSubscribe {
                only_project,
                last_seen_sequence_numbers,
            }))
            .await?;
        Ok(EventFeed::new(self, subscription))
    }

    pub(crate) async fn next_frame(&mut self) -> Result<(DaemonFrame, String), ClientError> {
        let line = self
            .lines_of_the_daemon
            .next_line()
            .await?
            .ok_or(ClientError::ConnectionClosed)?;
        Ok((DaemonFrame::from_line(&line)?, line))
    }

    async fn call<Answer: DeserializeOwned>(
        &mut self,
        operation: Operation,
    ) -> Result<Answer, ClientError> {
        self.last_request_id += 1;
        let request = Request {
            id: self.last_request_id,
            operation,
        };
        let mut request_line = request.to_line()?;
        request_line.push('\n');
        self.to_the_daemon
            .write_all(request_line.as_bytes())
            .await?;
        match self.next_frame().await? {
            (
                DaemonFrame::Response(Response {
                    outcome: Err(refusal),
                    ..
                }),
                _,
            ) => Err(ClientError::Refused {
                message: refusal.message,
            }),
            (
                DaemonFrame::Response(Response {
                    id: Some(answered_request_id),
                    outcome: Ok(result),
                }),
                _,
            ) if answered_request_id == request.id => Ok(serde_json::from_value(result)?),
            (_, line) => Err(ClientError::UnexpectedFrame { line }),
        }
    }
}
