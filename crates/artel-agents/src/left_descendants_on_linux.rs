use std::collections::HashSet;
use std::ffi::OsString;
use std::io;

use rustix::process::{Pid, getpid, set_child_subreaper};

use super::running_processes::FIRST_PROCESS;

pub(crate) fn keep_those_left_to_this_process(
    _an_adopter_replaces_nothing: Option<&[OsString]>,
) -> io::Result<()> {
    set_child_subreaper(Some(getpid()))?;
    Ok(())
}

pub(crate) fn may_have_adopted(
    parent: sysinfo::Pid,
    those_above_this_process: &HashSet<sysinfo::Pid>,
) -> bool {
    parent.as_u32() == FIRST_PROCESS || those_above_this_process.contains(&parent)
}

pub(crate) fn keeper_of_one_left_behind(_its_keeper_is_its_parent: Pid) -> Option<Pid> {
    None
}
