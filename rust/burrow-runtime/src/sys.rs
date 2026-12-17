//! The one syscall `burrow-runtime` needs that has no safe wrapper: `tgkill(2)`, to signal a
//! single thread (see `freeze`).
#![allow(unsafe_code)]

use std::io;

/// Sends `sig` to thread `tid` of process `tgid`.
pub fn tgkill(tgid: i32, tid: i32, sig: i32) -> io::Result<()> {
    // SAFETY: tgkill takes three integers and touches no memory of ours; a stale or foreign
    // pid/tid only makes it fail with ESRCH or EPERM.
    let r = unsafe { libc::syscall(libc::SYS_tgkill, tgid, tid, sig) };
    if r == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
