use crate::changes_of_the_copy::ChangesOfTheCopy;

pub struct SavedCheckpoint {
    pub commit: String,
    pub changes_of_the_copy: Option<ChangesOfTheCopy>,
}
