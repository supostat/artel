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
    #[error("task {task} is paused already")]
    TaskIsPausedAlready { task: u64 },
    #[error("task {task} is not paused")]
    TaskIsNotPaused { task: u64 },
    #[error("task {task} runs neither a turn nor a gate now")]
    NothingToStop { task: u64 },
}
