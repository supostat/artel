use std::fs::{self, DirBuilder};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

const ONLY_FOR_THE_OWNER: u32 = 0o700;

pub fn make_an_empty_private_folder(folder: &Path) -> io::Result<()> {
    remove_the_folder_if_it_is_there(folder)?;
    DirBuilder::new()
        .recursive(true)
        .mode(ONLY_FOR_THE_OWNER)
        .create(folder)
}

pub fn remove_the_folder_if_it_is_there(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(failure) if failure.kind() != io::ErrorKind::NotFound => Err(failure),
        _ => Ok(()),
    }
}
