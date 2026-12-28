use artel_core::attention::{
    AttentionAnswer, AttentionItem, AttentionMatter, DecisionOption, DecisionPoint,
};
use artel_core::settings::ProjectSettings;
use artel_core::task::{
    FailedCommand, NewTask, Remark, RemarkPlace, TaskCommand, TaskCommandRefusal, TaskState,
    last_lines,
};
use artel_core::workflow::WorkflowTemplate;
use artel_proto::{
    AttentionOption, BodyReference, ChosenAnswer, EventKind, ListedAttention, ListedTask,
    ResponseError, Restoration, RestorePoint, ReviewRemark, ShownGate, ShownStep, ShownTask,
    StepLeave, TaskAddress, TaskCreate, TaskList, TaskOutcome, TaskRestore, TaskReturnToStep,
    WrittenRemark,
};
use artel_worktree::Checkpoint;
use jiff::Timestamp;

use super::{Answer, Daemon};
use crate::daemon_error::DaemonError;
use crate::task_run::TaskRun;

impl Daemon {
    pub(super) fn create_task(&mut self, task_create: TaskCreate) -> Result<Answer, ResponseError> {
        let TaskCreate {
            project,
            workflow,
            title,
            branch,
        } = task_create;
        self.journal(&project)?;
        let title = title.trim();
        if title.is_empty() {
            return Err(DaemonError::EmptyTitle.into());
        }
        let copies = self.copies_of(&project)?;
        let project_settings = self.project_settings(&project)?;
        let template = self.workflow_template(&project, &workflow, &project_settings)?;
        if let Some(branch) = &branch {
            self.refuse_the_branch_of_an_open_task(&project, branch)?;
            self.refuse_the_branch_of_an_abandoned_task(&project, branch)?;
            copies
                .refuse_a_branch_unfit_for_a_copy(branch, None)
                .map_err(DaemonError::from)?;
        }
        let new_task = NewTask {
            number: self.next_number_in(&project),
            title: title.to_owned(),
            existing_branch: branch,
            continuation: None,
        };
        self.begin_task(project, new_task, &template, &project_settings)
    }

    pub(super) fn workflow_template(
        &self,
        project: &str,
        workflow: &str,
        project_settings: &ProjectSettings,
    ) -> Result<WorkflowTemplate, DaemonError> {
        Ok(WorkflowTemplate::find(
            workflow,
            &self.data_directory.project_directory(project)?,
            &self.data_directory,
            project_settings.roles(),
        )?)
    }

    pub(super) fn next_number_in(&self, project: &str) -> u64 {
        let last_number_in_the_project = self
            .tasks
            .keys()
            .filter(|task| task.project == project)
            .map(|task| task.task)
            .max()
            .unwrap_or(0);
        last_number_in_the_project + 1
    }

    pub(super) fn begin_task(
        &mut self,
        project: String,
        new_task: NewTask,
        template: &WorkflowTemplate,
        project_settings: &ProjectSettings,
    ) -> Result<Answer, ResponseError> {
        let task = TaskAddress {
            project,
            task: new_task.number,
        };
        let mut creation =
            TaskState::creation(new_task, template, project_settings, Timestamp::now()).into_iter();
        let Some(task_created) = creation.next() else {
            return Err(ResponseError::internal_error(
                "the creation of a task gave no event",
            ));
        };
        let task_created = self.record(&task.project, task_created, None)?;
        let Some(run) = TaskRun::folded(task.task, std::slice::from_ref(&task_created)) else {
            return Err(ResponseError::internal_error(
                "the first event of a task does not create it",
            ));
        };
        self.tasks.insert(task.clone(), run);
        for occurrence in creation {
            self.record(&task.project, occurrence, None)?;
        }
        self.let_the_task_move_again(&task);
        Answer::of(self.listed_task(&task)?)
    }

    pub(super) fn refuse_the_branch_of_an_open_task(
        &self,
        project: &str,
        branch: &str,
    ) -> Result<(), DaemonError> {
        let open_task_on_the_branch = self.tasks.iter().find(|(task, run)| {
            task.project == project
                && run.state.outcome().is_none()
                && run.history.branch() == Some(branch)
        });
        match open_task_on_the_branch {
            Some((task, _)) => Err(DaemonError::BranchOfOpenTask {
                branch: branch.to_owned(),
                task: task.clone(),
            }),
            None => Ok(()),
        }
    }

    fn refuse_the_branch_of_an_abandoned_task(
        &self,
        project: &str,
        branch: &str,
    ) -> Result<(), DaemonError> {
        let last_task_on_the_branch = self
            .tasks
            .iter()
            .filter(|(task, run)| task.project == project && run.history.branch() == Some(branch))
            .max_by_key(|(task, _)| task.task);
        match last_task_on_the_branch {
            Some((task, run)) if run.state.outcome() == Some(TaskOutcome::Abandoned) => {
                Err(DaemonError::BranchOfAbandonedTask {
                    branch: branch.to_owned(),
                    task: task.clone(),
                })
            }
            _ => Ok(()),
        }
    }

    pub(super) fn list_tasks(&self, task_list: &TaskList) -> Result<Answer, ResponseError> {
        if let Some(project) = &task_list.only_project {
            self.journal(project)?;
        }
        Answer::of(
            self.tasks
                .iter()
                .filter(|(task, _)| {
                    task_list
                        .only_project
                        .as_ref()
                        .is_none_or(|project| &task.project == project)
                })
                .map(|(task, run)| listed(task, run))
                .collect::<Vec<_>>(),
        )
    }

    pub(super) fn show_task(&self, task: &TaskAddress) -> Result<Answer, ResponseError> {
        let run = self.run(task)?;
        let current_step = run.state.current_step().map(|step| step.id.as_str());
        let steps = run
            .state
            .steps()
            .iter()
            .map(|step| {
                let is_current = current_step == Some(step.id.as_str());
                let gate_record = run.history.gate_of(&step.id);
                ShownStep {
                    id: step.id.clone(),
                    mode: run
                        .state
                        .current_mode()
                        .filter(|_| is_current)
                        .unwrap_or(step.mode),
                    role: step.role.clone(),
                    progress: run.progress_of(step),
                    gate: (!step.gate.is_empty()).then(|| ShownGate {
                        commands: step.gate.clone(),
                        state: gate_record.state,
                        attempt: gate_record.attempt,
                    }),
                    condition: run.history.condition_of(step),
                }
            })
            .collect();
        let continued_task = run.history.continues();
        let next_task = self.task_that_continues(task);
        let remarks = if next_task.is_none() {
            run.remarks_not_worked_off()
                .into_iter()
                .map(WrittenRemark::from)
                .collect()
        } else {
            Vec::new()
        };
        Answer::of(ShownTask {
            project: task.project.clone(),
            task: task.task,
            title: run.state.title().to_owned(),
            workflow: run.history.workflow().to_owned(),
            paused: run.state.is_paused(),
            skipped_after_the_pause: run.state.skips_its_last_step_after_the_pause(),
            outcome: run.state.outcome(),
            continues: continued_task.map(|continued_task| continued_task.task),
            saved_work: continued_task.and_then(|continued_task| continued_task.saved_work.clone()),
            continued_by: next_task.map(|next_task| next_task.task),
            last_turn: run.state.last_turn(),
            copy: run.history.copy().cloned(),
            removed_copy: run
                .history
                .removal_by_term()
                .map(|removal| removal.removed_copy.clone()),
            branch: run.shown_branch(),
            steps,
            refusals: run.history.refusals().to_vec(),
            remarks,
            stalled: run.stalled.clone(),
        })
    }

    pub(super) fn command_of_the_human(
        &mut self,
        task: &TaskAddress,
        command: TaskCommand,
    ) -> Result<Answer, ResponseError> {
        self.handle(task, command, None)?;
        self.let_the_task_move_again(task);
        Answer::of(self.listed_task(task)?)
    }

    pub(super) fn return_to_step(
        &mut self,
        task_return_to_step: TaskReturnToStep,
    ) -> Result<Answer, ResponseError> {
        let TaskReturnToStep {
            project,
            task,
            step,
            remark,
        } = task_return_to_step;
        self.command_of_the_human(
            &TaskAddress { project, task },
            TaskCommand::LeaveStep(StepLeave::Return { to: step, remark }),
        )
    }

    pub(super) fn answer_attention(
        &mut self,
        attention_answer: artel_proto::AttentionAnswer,
    ) -> Result<Answer, ResponseError> {
        let artel_proto::AttentionAnswer {
            project,
            task,
            attention,
            answer,
        } = attention_answer;
        self.command_of_the_human(
            &TaskAddress { project, task },
            TaskCommand::AnswerAttention {
                attention,
                answer: match answer {
                    ChosenAnswer::Option(option) => AttentionAnswer::Option(option),
                    ChosenAnswer::Text(text) => AttentionAnswer::Text(text),
                },
            },
        )
    }

    pub(super) fn add_remark(
        &mut self,
        review_remark: ReviewRemark,
    ) -> Result<Answer, ResponseError> {
        let ReviewRemark {
            project,
            task,
            text,
            file,
            line,
        } = review_remark;
        let place = match (file, line) {
            (Some(file), line) => Some(RemarkPlace { file, line }),
            (None, Some(line)) => return Err(DaemonError::RemarkLineWithoutFile { line }.into()),
            (None, None) => None,
        };
        let task = TaskAddress { project, task };
        self.refuse_a_continued_task(&task)?;
        self.command_of_the_human(&task, TaskCommand::AddRemark(Remark { text, place }))
    }

    pub(super) fn restore_task(
        &mut self,
        task_restore: &TaskRestore,
    ) -> Result<Answer, ResponseError> {
        let task = TaskAddress {
            project: task_restore.project.clone(),
            task: task_restore.task,
        };
        let run = self.run(&task)?;
        if run.state.outcome().is_some() {
            return Err(
                DaemonError::from(TaskCommandRefusal::TaskClosed { task: task.task }).into(),
            );
        }
        if run.has_a_turn_or_work_in_progress() {
            return Err(DaemonError::TaskIsBusy { task }.into());
        }
        let Some(branch_of_the_task) = run.history.copy().map(|copy| copy.branch.clone()) else {
            return Err(DaemonError::NoWorkingCopy { task }.into());
        };
        let Some(copy) = self
            .copies_of(&task.project)?
            .of_task(task.task)
            .map_err(DaemonError::from)?
        else {
            return Err(DaemonError::NoWorkingCopy { task }.into());
        };
        let restored_checkpoint = match task_restore.to {
            RestorePoint::BeforeTurn(turn) => Checkpoint::BeforeTurn { turn },
            RestorePoint::BeforeRestore(event) => Checkpoint::BeforeRestore { event },
        };
        let saving_event = self.journal(&task.project)?.last_sequence_number() + 1;
        let commit_before_the_restore = copy
            .restore(restored_checkpoint, saving_event, &branch_of_the_task)
            .map_err(DaemonError::from)?;
        let restoration = Restoration {
            restored: restored_checkpoint.reference(task.task),
            saved_before_the_restore: Checkpoint::BeforeRestore {
                event: saving_event,
            }
            .reference(task.task),
            saving_event,
        };
        let checkpoint_saved = self.occurrence_of_task(
            &task,
            EventKind::CheckpointSaved {
                reference: restoration.saved_before_the_restore.clone(),
                commit: Some(commit_before_the_restore),
            },
        )?;
        self.record(&task.project, checkpoint_saved, None)?;
        let checkpoint_restored = self.occurrence_of_task(
            &task,
            EventKind::CheckpointRestored {
                reference: restoration.restored.clone(),
            },
        )?;
        self.record(&task.project, checkpoint_restored, None)?;
        Answer::of(restoration)
    }

    pub(super) fn list_attention(&self) -> Result<Answer, ResponseError> {
        let mut listed_attention = Vec::new();
        for (task, run) in &self.tasks {
            for attention_item in run.state.attention_items() {
                listed_attention.push(self.listed_attention_item(task, attention_item)?);
            }
        }
        Answer::of(listed_attention)
    }

    fn listed_task(&self, task: &TaskAddress) -> Result<ListedTask, DaemonError> {
        Ok(listed(task, self.run(task)?))
    }

    fn listed_attention_item(
        &self,
        task: &TaskAddress,
        attention_item: AttentionItem,
    ) -> Result<ListedAttention, DaemonError> {
        let AttentionItem {
            number,
            step,
            matter,
            ..
        } = attention_item;
        let mut listed = ListedAttention {
            project: task.project.clone(),
            task: task.task,
            number,
            step,
            reason: matter.reason(),
            question: String::new(),
            options: Vec::new(),
            recommended: None,
            rationale: None,
            output: None,
        };
        match matter {
            AttentionMatter::AgentQuestion(decision_point)
            | AttentionMatter::ReturnCeiling(decision_point)
            | AttentionMatter::BranchBehind(decision_point) => {
                show_decision_point(&mut listed, decision_point);
            }
            AttentionMatter::StepApproval {
                decision_point,
                failed_count,
            }
            | AttentionMatter::GateProtection {
                decision_point,
                failed_count,
            } => {
                show_decision_point(&mut listed, decision_point);
                if let Some(failed_count) = failed_count {
                    listed.output = Some(self.outputs_of(task, vec![failed_count])?);
                }
            }
            AttentionMatter::AttemptCeiling {
                decision_point,
                output,
            }
            | AttentionMatter::BranchNotReady {
                decision_point,
                output_of_the_sync: output,
            }
            | AttentionMatter::ConditionUnknown {
                decision_point,
                output,
            }
            | AttentionMatter::StackSnapshotFailed {
                decision_point,
                output,
            } => {
                show_decision_point(&mut listed, decision_point);
                if let Some(output) = self.text_of_body(task, output)? {
                    let output_tail_lines =
                        self.project_settings(&task.project)?.gate_output_tail();
                    listed.output = Some(last_lines(&output, output_tail_lines));
                }
            }
            AttentionMatter::BaseGateRed {
                decision_point,
                red_commands,
                failed_count,
            } => {
                show_decision_point(&mut listed, decision_point);
                let failed_commands = red_commands.into_iter().chain(failed_count).collect();
                listed.output = Some(self.outputs_of(task, failed_commands)?);
            }
            AttentionMatter::PermissionRequest(permission_request) => {
                listed.question = permission_request.description;
                listed.options = permission_request
                    .options
                    .into_iter()
                    .map(|option| AttentionOption {
                        id: option.id,
                        label: option.name,
                    })
                    .collect();
            }
            AttentionMatter::Blocked { reason } => {
                listed.question = format!("The agent cannot go on: {reason}");
            }
            AttentionMatter::CopySetupFailed {
                exit_code,
                timed_out,
                output,
            } => {
                listed.question = match (timed_out, exit_code) {
                    (true, _) => "`setup` of the working copy was stopped because it ran longer \
                                  than its time limit. Run it again or abandon the task?"
                        .to_owned(),
                    (false, Some(exit_code)) => format!(
                        "`setup` of the working copy failed with exit code {exit_code}. \
                         Run it again or abandon the task?"
                    ),
                    (false, None) => "The working copy could not be prepared. \
                                      Try again or abandon the task?"
                        .to_owned(),
                };
                listed.options = retry_or_abandon("Prepare the working copy again");
                listed.output = self.text_of_body(task, output)?;
            }
            AttentionMatter::NoAgentEngaged { reason, rejections } => {
                listed.question = format!(
                    "The step has no agent to work on it: {reason}. \
                     Try again or abandon the task?"
                );
                listed.options = retry_or_abandon("Engage an agent again");
                listed.output = self.text_of_body(task, rejections)?;
            }
            AttentionMatter::TurnTimedOut => {
                "The turn of the agent was stopped because it ran longer than its time limit. \
                 Give the step another turn or abandon the task?"
                    .clone_into(&mut listed.question);
                listed.options = retry_or_abandon("Give the step another turn");
            }
            AttentionMatter::TurnsKeepFailing {
                failed_turns_in_a_row,
                last_failure,
            } => {
                listed.question = format!(
                    "The turns of the agent keep failing: {failed_turns_in_a_row} in a row. \
                     Give the step another turn or abandon the task?"
                );
                listed.options = retry_or_abandon("Give the step another turn");
                listed.output = self.text_of_body(task, last_failure)?;
            }
            AttentionMatter::SignInRequired { agent, failure } => {
                listed.question = format!(
                    "{} is signed out of its account. Sign in with its own command line, \
                     then give the step another turn, or abandon the task?",
                    shown_agent(agent)
                );
                listed.options = retry_or_abandon("Give the step another turn");
                listed.output = self.text_of_body(task, failure)?;
            }
            AttentionMatter::ProviderUnavailable {
                agent,
                began_at,
                next_turn_at,
                last_failure,
            } => {
                let next_turn = next_turn_at
                    .map(|moment| format!(" The next turn starts at {moment:.0}."))
                    .unwrap_or_default();
                listed.question = format!(
                    "{} cannot reach its provider since {began_at:.0}.{next_turn} \
                     Give the step a turn now or abandon the task?",
                    shown_agent(agent)
                );
                listed.options = retry_or_abandon("Give the step a turn now");
                listed.output = self.text_of_body(task, last_failure)?;
            }
            AttentionMatter::NoReadySignal => {
                "The turn ended without a ready signal: signal that the step is ready \
                 or tell the agent how to go on."
                    .clone_into(&mut listed.question);
            }
        }
        Ok(listed)
    }

    fn outputs_of(
        &self,
        task: &TaskAddress,
        failed_commands: Vec<FailedCommand>,
    ) -> Result<String, DaemonError> {
        let output_tail_lines = self.project_settings(&task.project)?.gate_output_tail();
        let mut outputs = Vec::new();
        for failed_command in failed_commands {
            let failure = failed_command.failure();
            outputs.push(match self.text_of_body(task, failed_command.output)? {
                Some(output) => format!("{failure}\n{}", last_lines(&output, output_tail_lines)),
                None => failure,
            });
        }
        Ok(outputs.join("\n"))
    }

    pub(super) fn text_of_body(
        &self,
        task: &TaskAddress,
        body: Option<BodyReference>,
    ) -> Result<Option<String>, DaemonError> {
        let Some(body) = body else {
            return Ok(None);
        };
        let written = self.journal(&task.project)?.read_body(&body)?;
        Ok(Some(String::from_utf8_lossy(&written).into_owned()))
    }
}

fn show_decision_point(listed: &mut ListedAttention, decision_point: DecisionPoint) {
    listed.question = decision_point.question;
    listed.options = decision_point
        .options
        .into_iter()
        .map(|option| AttentionOption {
            id: option.id,
            label: option.label,
        })
        .collect();
    listed.recommended = decision_point.recommended;
    listed.rationale = decision_point.rationale;
}

fn shown_agent(agent: Option<String>) -> String {
    agent.map_or_else(
        || "The agent".to_owned(),
        |agent| format!("Agent `{agent}`"),
    )
}

fn retry_or_abandon(what_retry_does: &str) -> Vec<AttentionOption> {
    vec![
        AttentionOption {
            id: DecisionOption::RETRY.to_owned(),
            label: what_retry_does.to_owned(),
        },
        AttentionOption {
            id: DecisionOption::ABANDON.to_owned(),
            label: "Abandon the task".to_owned(),
        },
    ]
}

fn listed(task: &TaskAddress, run: &TaskRun) -> ListedTask {
    ListedTask {
        project: task.project.clone(),
        task: task.task,
        title: run.state.title().to_owned(),
        step: run.state.current_step().map(|step| step.id.clone()),
        paused: run.state.is_paused(),
        skipped_after_the_pause: run.state.skips_its_last_step_after_the_pause(),
        outcome: run.state.outcome(),
        continues: run
            .history
            .continues()
            .map(|continued_task| continued_task.task),
    }
}
