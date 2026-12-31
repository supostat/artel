#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EndOfTheKeeper {
    Ordinary,
    GaveUp,
    Lost,
}
