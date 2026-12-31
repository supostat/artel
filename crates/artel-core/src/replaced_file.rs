use std::fs::{File, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

pub(crate) fn replace_the_file(
    directory: &Path,
    name: impl AsRef<Path>,
    content: &[u8],
    permissions: u32,
) -> io::Result<File> {
    let mut written = tempfile::Builder::new()
        .permissions(Permissions::from_mode(permissions))
        .tempfile_in(directory)?;
    written.write_all(content)?;
    written
        .persist(directory.join(name))
        .map_err(|failure| failure.error)
}
