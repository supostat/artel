use std::ffi::OsString;
use std::io;

use rustix::process::{Pid, getpid, set_child_subreaper};

pub(crate) fn keep_those_left_to_this_process(
    _an_adopter_replaces_nothing: Option<&[OsString]>,
) -> io::Result<()> {
    set_child_subreaper(Some(getpid()))?;
    Ok(())
}

pub(crate) fn is_left_to(_process: Pid, _an_adopter_is_the_parent: Pid) -> bool {
    false
}
