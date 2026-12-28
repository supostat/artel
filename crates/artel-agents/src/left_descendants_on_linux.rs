use std::ffi::OsString;
use std::io;

use rustix::process::{Pid, getpid, set_child_subreaper};

pub(crate) fn keep_those_left_to_this_process(
    _an_adopter_replaces_nothing: Option<&[OsString]>,
) -> io::Result<()> {
    set_child_subreaper(Some(getpid()))?;
    Ok(())
}

pub(crate) fn keeper_of_one_left_behind(_its_keeper_is_its_parent: Pid) -> Option<Pid> {
    None
}
