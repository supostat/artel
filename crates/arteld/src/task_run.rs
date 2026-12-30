use std::thread::JoinHandle;

use artel_agents::SessionLimits;
use artel_core::task::{Effect, Remark, SessionOpening, StartOfWork, TaskState};
use artel_proto::{Event, ShownBranch, ShownStack, StepProgress, TaskOutcome, TaskStep};

use crate::agent_session::AgentSession;
use crate::command_list_run::CommandListRun;
use crate::command_purpose::CommandPurpose;
use crate::copy_script_run::CopyScriptRun;
use crate::provider_pause::ProviderPause;
use crate::recorded_closing::RecordedClosing;
use crate::session_thread::SessionThread;
use crate::task_history::TaskHistory;

pub struct TaskRun {
    pub state: TaskState,
    pub history: TaskHistory,
    pub work: Option<Work>,
    pub last_command_list: Option<JoinHandle<()>>,
    pub session: Option<AgentSession>,
    pub provider_pause: Option<ProviderPause>,
    pub stalled: Option<String>,
}

pub enum Work {
    PreparingCopy(CopyScriptRun),
    OpeningSession {
        serial: u64,
        opening: SessionOpening,
        thread: SessionThread,
    },
    SavingCheckpoint {
        turn: u64,
        output_tail_lines: u32,
        limits: SessionLimits,
    },
    RunningCommands(CommandListRun),
    CheckingBranch {
        after_event: u64,
    },
    SynchronizingBranch(CopyScriptRun),
    UndoingSync,
    CheckingStep {
        after_event: u64,
    },
    ReturningFiles,
    FoldingCopy {
        _teardown_ends_when_dropped: CopyScriptRun,
    },
    RemovingCopy {
        after_days: u64,
    },
}

impl TaskRun {
    pub fn folded(task: u64, events: &[Event]) -> Option<Self> {
        Some(Self {
            state: TaskState::fold(task, events)?,
            history: TaskHistory::of(task, events),
            work: None,
            last_command_list: None,
            session: None,
            provider_pause: None,
            stalled: None,
        })
    }

    pub fn apply(&mut self, event: &Event) {
        self.state.apply(event);
        self.history.apply(event);
    }

    pub fn progress_of(&self, step: &TaskStep) -> StepProgress {
        let is_current = self
            .state
            .current_step()
            .is_some_and(|current_step| current_step.id == step.id);
        match self.history.progress_of_finished(&step.id) {
            Some(progress) => progress,
            None if is_current => StepProgress::Current,
            None => StepProgress::Waiting,
        }
    }

    pub fn shown_branch(&self) -> Option<ShownBranch> {
        let last_check = self.history.last_branch_check();
        Some(ShownBranch {
            name: self.history.branch()?.to_owned(),
            last_check: last_check.cloned(),
            sync_refused: last_check
                .and_then(|last_check| last_check.lag.as_ref())
                .is_some_and(|lag| self.state.refuses_the_sync_with(&lag.main_commit)),
        })
    }

    pub fn shown_stack(&self) -> Option<ShownStack> {
        if !self.state.has_a_stack_state() {
            return None;
        }
        if self.state.holds_the_step_for_a_restore() {
            return Some(ShownStack::Restoring);
        }
        if self.saves_the_stack_now() {
            return Some(ShownStack::Saving);
        }
        Some(match self.state.stack_state() {
            Some(stack_state) => ShownStack::Saved {
                moment: stack_state.moment.clone(),
            },
            None => ShownStack::NotSaved,
        })
    }

    fn saves_the_stack_now(&self) -> bool {
        matches!(
            &self.work,
            Some(Work::RunningCommands(command_list))
                if matches!(command_list.purpose(), CommandPurpose::StackSnapshot { .. })
        )
    }

    pub fn remarks_not_worked_off(&self) -> Vec<Remark> {
        let taken_from_the_earlier_task = match self.state.outcome() {
            Some(TaskOutcome::Abandoned) => self.history.remarks_to_work_on(),
            Some(TaskOutcome::Done) | None => &[],
        };
        [taken_from_the_earlier_task, self.state.remarks()].concat()
    }

    pub fn drop_what_is_no_longer_awaited(&mut self, awaited_effect: Option<&Effect>) {
        let work_is_still_awaited = match (&self.work, awaited_effect) {
            (
                None
                | Some(
                    Work::PreparingCopy(_)
                    | Work::FoldingCopy { .. }
                    | Work::RemovingCopy { .. }
                    | Work::SynchronizingBranch(_)
                    | Work::UndoingSync
                    | Work::ReturningFiles,
                ),
                _,
            ) => true,
            (Some(Work::OpeningSession { opening, .. }), Some(Effect::OpenSession(awaited))) => {
                opening == awaited
            }
            (Some(Work::OpeningSession { .. }), Some(Effect::StartTurn { .. })) => {
                self.session.is_none()
            }
            (
                Some(Work::SavingCheckpoint { turn, .. }),
                Some(Effect::StartTurn { turn: due, .. }),
            ) => turn == due,
            (Some(Work::RunningCommands(command_list)), Some(Effect::RunBaseGate { .. })) => {
                command_list.purpose() == &CommandPurpose::BaseGate
            }
            (
                Some(Work::RunningCommands(command_list)),
                Some(Effect::CheckCondition { step, .. }),
            ) => command_list.purpose() == &CommandPurpose::Condition { step: step.clone() },
            (
                Some(Work::RunningCommands(command_list)),
                Some(Effect::SaveStackState { number }),
            ) => command_list.purpose() == &CommandPurpose::StackSnapshot { number: *number },
            (
                Some(Work::RunningCommands(command_list)),
                Some(Effect::ReturnStackState { number, state }),
            ) => {
                command_list.purpose()
                    == &CommandPurpose::StackRestore {
                        restore: *number,
                        state: *state,
                    }
            }
            (Some(Work::RunningCommands(command_list)), Some(Effect::RunGate { attempt, .. })) => {
                command_list.purpose() == &CommandPurpose::Gate { attempt: *attempt }
            }
            (
                Some(Work::RunningCommands(command_list)),
                Some(Effect::RunQuickCheck { turn, .. }),
            ) => command_list.purpose() == &CommandPurpose::QuickCheck { turn: *turn },
            (Some(Work::RunningCommands(command_list)), Some(Effect::CountTests { .. })) => {
                command_list.purpose() == &CommandPurpose::TestCount
            }
            (Some(Work::CheckingBranch { .. }), Some(Effect::CheckBranch { .. }))
            | (Some(Work::CheckingStep { .. }), Some(Effect::CheckStep { .. })) => true,
            _ => false,
        };
        if !work_is_still_awaited {
            self.work = None;
        }
        if let Some(Work::SynchronizingBranch(sync)) = &self.work
            && !matches!(awaited_effect, Some(Effect::SynchronizeBranch { .. }))
        {
            sync.stop();
        }
        if !self.waits_out_the_awaited_pause(awaited_effect) {
            self.provider_pause = None;
        }
        if self.state.outcome().is_some() {
            self.session = None;
            if let Some(Work::PreparingCopy(setup)) = &self.work {
                setup.stop();
            }
        }
    }

    pub fn end_the_work_in_progress(&mut self) {
        self.work = None;
        self.session = None;
        self.provider_pause = None;
    }

    pub fn waits_out_the_awaited_pause(&self, awaited_effect: Option<&Effect>) -> bool {
        matches!(
            (&self.provider_pause, awaited_effect),
            (Some(pause), Some(Effect::WaitForTheProvider { until })) if pause.lasts_until(*until)
        )
    }

    pub fn runs_commands(&self, serial: u64) -> bool {
        matches!(
            &self.work,
            Some(Work::RunningCommands(command_list)) if command_list.serial() == serial
        )
    }

    pub fn runs_a_check_of_the_step(&self) -> bool {
        matches!(
            &self.work,
            Some(Work::RunningCommands(command_list)) if matches!(
                command_list.purpose(),
                CommandPurpose::Gate { .. } | CommandPurpose::QuickCheck { .. }
            )
        )
    }

    pub fn teardown_is_not_over(&self) -> bool {
        self.work.is_some() || !self.state.pending_effects().is_empty()
    }

    pub fn closing_with_nothing_left_to_do(
        &self,
        start_of_work: StartOfWork,
    ) -> Option<RecordedClosing> {
        if self.state.outcome().is_none() || self.teardown_is_not_over() {
            return None;
        }
        self.history
            .closing()
            .filter(|closing| !start_of_work.waits_for_an_answer_about_the_event(closing.by_event))
    }

    pub fn holds_back_the_undoing_of_its_sync(&self, start_of_work: StartOfWork) -> bool {
        self.history.unfinished_sync().is_some_and(|sync| {
            start_of_work.waits_for_an_answer_about_the_event(sync.started_by_event)
        })
    }

    pub fn holds_back_what_an_unverified_line_began(&self, start_of_work: StartOfWork) -> bool {
        self.holds_back_the_undoing_of_its_sync(start_of_work)
            || self
                .state
                .holds_back_what_an_unverified_line_began(start_of_work)
    }

    pub fn has_a_turn_or_work_in_progress(&self) -> bool {
        self.work.is_some()
            || self
                .session
                .as_ref()
                .is_some_and(|session| session.open_turn.is_some())
    }
}
