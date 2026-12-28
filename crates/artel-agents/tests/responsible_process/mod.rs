use std::ffi::c_void;
use std::mem;

use rustix::process::Pid;

type PidResponsibleFor = unsafe extern "C" fn(libc::pid_t) -> libc::pid_t;

pub fn process_responsible_for(process: Pid) -> Pid {
    let responsible = unsafe {
        let address = libc::dlsym(
            libc::RTLD_DEFAULT,
            c"responsibility_get_pid_responsible_for_pid".as_ptr(),
        );
        assert!(!address.is_null());
        mem::transmute::<*mut c_void, PidResponsibleFor>(address)(process.as_raw_pid())
    };
    Pid::from_raw(responsible).unwrap()
}
