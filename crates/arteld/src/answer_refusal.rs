use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AnswerRefusal {
    #[error("there is no open item in the attention queue")]
    NothingIsAsked,
    #[error(
        "item {attention} is not open, item {open_item} is: \
         look at what was found with `artel attention list`"
    )]
    NotTheOpenItem { attention: u64, open_item: u64 },
    #[error(
        "item {attention} was not shown since the files changed last: \
         look at what was found with `artel attention list`"
    )]
    NotShown { attention: u64 },
    #[error(
        "item {attention} was not shown since the processes changed last: \
         look at what was found with `artel attention list`"
    )]
    ProcessesNotShown { attention: u64 },
    #[error("item {attention} has no option `{option}`")]
    NoSuchOption { attention: u64, option: String },
    #[error("item {attention} takes one of its options, not an answer in words")]
    AnswerInWords { attention: u64 },
}
