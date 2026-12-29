use std::fs::{self, DirBuilder, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::Path;

const OPEN_TO_THE_OWNER_ONLY: u32 = 0o700;

pub fn create_private_directory(directory: &Path) -> io::Result<()> {
    DirBuilder::new()
        .recursive(true)
        .mode(OPEN_TO_THE_OWNER_ONLY)
        .create(directory)?;
    fs::set_permissions(directory, Permissions::from_mode(OPEN_TO_THE_OWNER_ONLY))
}
