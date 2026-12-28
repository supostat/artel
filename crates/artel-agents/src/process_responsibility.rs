use std::convert::Infallible;
use std::env;
use std::ffi::{CStr, CString, NulError, OsString, c_char, c_int, c_short, c_void};
use std::io;
use std::iter;
use std::mem;
use std::os::unix::ffi::OsStringExt;
use std::ptr;
use std::sync::OnceLock;

use rustix::process::Pid;

const SETTER_OF_THE_DISCLAIM: &CStr = c"responsibility_spawnattrs_setdisclaim";
const LOOK_AT_THE_RESPONSIBLE_PROCESS: &CStr = c"responsibility_get_pid_responsible_for_pid";
const DISCLAIMED: c_int = 1;

type SetDisclaim = unsafe extern "C" fn(*mut libc::posix_spawnattr_t, c_int) -> c_int;
type PidResponsibleFor = unsafe extern "C" fn(libc::pid_t) -> libc::pid_t;

pub(crate) struct ProcessResponsibility {
    set_disclaim: SetDisclaim,
    pid_responsible_for: PidResponsibleFor,
}

struct SpawnAttributes {
    attributes: libc::posix_spawnattr_t,
}

impl ProcessResponsibility {
    pub(crate) fn offered_by_the_system() -> io::Result<&'static Self> {
        static OFFERED: OnceLock<Result<ProcessResponsibility, &CStr>> = OnceLock::new();
        OFFERED
            .get_or_init(Self::look_up)
            .as_ref()
            .map_err(|missing| {
                io::Error::new(
                    io::ErrorKind::Unsupported,
                    format!("macOS does not offer `{}`", missing.to_string_lossy()),
                )
            })
    }

    fn look_up() -> Result<Self, &'static CStr> {
        let set_disclaim = address_of(SETTER_OF_THE_DISCLAIM)?;
        let pid_responsible_for = address_of(LOOK_AT_THE_RESPONSIBLE_PROCESS)?;
        Ok(unsafe {
            Self {
                set_disclaim: mem::transmute::<*mut c_void, SetDisclaim>(set_disclaim),
                pid_responsible_for: mem::transmute::<*mut c_void, PidResponsibleFor>(
                    pid_responsible_for,
                ),
            }
        })
    }

    pub(crate) fn process_responsible_for(&self, process: Pid) -> Option<Pid> {
        let responsible = unsafe { (self.pid_responsible_for)(process.as_raw_pid()) };
        if responsible > 0 {
            Pid::from_raw(responsible)
        } else {
            None
        }
    }

    pub(crate) fn replace_this_program(&self, arguments: &[OsString]) -> io::Result<Infallible> {
        let program = CString::new(env::current_exe()?.into_os_string().into_vec())?;
        let arguments = arguments
            .iter()
            .map(|argument| CString::new(argument.clone().into_vec()))
            .collect::<Result<Vec<CString>, NulError>>()?;
        let pointers_to_the_arguments: Vec<*mut c_char> = iter::once(&program)
            .chain(&arguments)
            .map(|argument| argument.as_ptr().cast_mut())
            .chain([ptr::null_mut()])
            .collect();
        let mut replacement = SpawnAttributes::new()?;
        replacement.replace_the_calling_program()?;
        checked(unsafe { (self.set_disclaim)(&mut replacement.attributes, DISCLAIMED) })?;
        let refusal = unsafe {
            libc::posix_spawn(
                ptr::null_mut(),
                program.as_ptr(),
                ptr::null(),
                &replacement.attributes,
                pointers_to_the_arguments.as_ptr(),
                *libc::_NSGetEnviron(),
            )
        };
        Err(io::Error::from_raw_os_error(refusal))
    }
}

impl SpawnAttributes {
    fn new() -> io::Result<Self> {
        let mut attributes = ptr::null_mut();
        checked(unsafe { libc::posix_spawnattr_init(&mut attributes) })?;
        Ok(Self { attributes })
    }

    fn replace_the_calling_program(&mut self) -> io::Result<()> {
        let flags = c_short::try_from(libc::POSIX_SPAWN_SETEXEC).map_err(io::Error::other)?;
        checked(unsafe { libc::posix_spawnattr_setflags(&mut self.attributes, flags) })
    }
}

impl Drop for SpawnAttributes {
    fn drop(&mut self) {
        let _nothing_is_left_to_undo =
            unsafe { libc::posix_spawnattr_destroy(&mut self.attributes) };
    }
}

fn address_of(function: &'static CStr) -> Result<*mut c_void, &'static CStr> {
    let address = unsafe { libc::dlsym(libc::RTLD_DEFAULT, function.as_ptr()) };
    if address.is_null() {
        Err(function)
    } else {
        Ok(address)
    }
}

fn checked(code: c_int) -> io::Result<()> {
    match code {
        0 => Ok(()),
        refusal => Err(io::Error::from_raw_os_error(refusal)),
    }
}
