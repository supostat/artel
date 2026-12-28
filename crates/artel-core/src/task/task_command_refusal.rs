use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TaskCommandRefusal {
    #[error("task {task} is closed")]
    TaskClosed { task: u64 },
    #[error("task {task} does not wait for a ready signal now")]
    NotAwaitingReadySignal { task: u64 },
    #[error("task {task} has no step under review now")]
    NoStepUnderReview { task: u64 },
    #[error("task {task} has no open item {attention} in the attention queue")]
    NoSuchAttention { task: u64, attention: u64 },
    #[error("item {attention} of task {task} has no option `{option}`")]
    NoSuchOption {
        task: u64,
        attention: u64,
        option: String,
    },
    #[error("item {attention} of task {task} does not take such an answer")]
    AnswerNotAccepted { task: u64, attention: u64 },
    #[error("task {task} has no unsent message {message} in its queue")]
    NoSuchQueuedMessage { task: u64, message: u64 },
    #[error(
        "task {task} holds unsent messages in its queue ({messages}): \
         the agent reads them before the step goes on, or remove them"
    )]
    MessagesNotReadYet { task: u64, messages: usize },
    #[error("task {task} is leaving step `{step}` already")]
    StepIsBeingLeft { task: u64, step: String },
    #[error(
        "task {task} cannot return to step `{step}`, only to one of these: `{}`",
        reached_steps.join("`, `")
    )]
    NoStepToReturnTo {
        task: u64,
        step: String,
        reached_steps: Vec<String>,
    },
    #[error(
        "the steps of task {task} have changed since this plan was printed: \
         print them again with `artel task steps` and repeat the change"
    )]
    StepPlanIsOutdated { task: u64 },
    #[error(
        "task {task} has reached step `{step}`: it cannot be removed, renamed or moved, \
         and no step can be put before it"
    )]
    StepStaysInItsPlace { task: u64, step: String },
    #[error("task {task} has left step `{step}` behind: its `{field}` cannot be changed")]
    FinishedStepCannotChange {
        task: u64,
        step: String,
        field: &'static str,
    },
    #[error(
        "task {task} is on step `{step}`: its `{field}` cannot be changed, \
         only its `gate`, `quick`, `max_attempts` and `timeout`"
    )]
    CurrentStepCannotChange {
        task: u64,
        step: String,
        field: &'static str,
    },
    #[error("task {task} is paused already")]
    TaskIsPausedAlready { task: u64 },
    #[error("task {task} is not paused")]
    TaskIsNotPaused { task: u64 },
    #[error(
        "a restore of task {task} is not over: wait for its end, stop it with \
         `artel task stop` or answer its item in the attention queue"
    )]
    RestoreIsNotOver { task: u64 },
    #[error("the stack of task {task} was not saved for this restore point")]
    StackNotSavedForThePoint { task: u64 },
    #[error("task {task} runs neither a turn nor a gate now")]
    NothingToStop { task: u64 },
}
