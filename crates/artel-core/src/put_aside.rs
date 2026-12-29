use std::fs;
use std::io;
use std::path::Path;

pub(crate) fn put_aside(path: &Path, place_aside: &Path) -> io::Result<()> {
    let mut free_place = place_aside.to_owned();
    let mut number = 1;
    loop {
        match fs::symlink_metadata(&free_place) {
            Ok(_) => {
                number += 1;
                free_place = place_aside.with_added_extension(number.to_string());
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => break,
            Err(source) => return Err(source),
        }
    }
    fs::rename(path, &free_place)
}
