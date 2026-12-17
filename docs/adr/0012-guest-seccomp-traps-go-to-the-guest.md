# ADR-0012: A guest's own seccomp traps go to the guest

**Status:** Accepted (2026-12-17)

## Context
SPEC §6.3.1 had proot handle every seccomp SIGSYS as a trap of Android's app filter: emulate
the syscall and never pass the signal through. Guest programs can install seccomp filters
themselves. Firefox's content sandbox (and Chromium's seccomp-bpf sandbox) traps syscalls such
as `openat`, `newfstatat` and `sched_getaffinity` with `SECCOMP_RET_TRAP` and handles the
SIGSYS in-process, for example by forwarding file access to its parent process (the broker).
proot took those signals, so Firefox's handler never ran. Its content processes died of SIGSEGV
in a loop ("Gah. Your tab just crashed"; Tab S9 run 7, and reproduced in
`ci/plasma-proot-sim.sh`'s guest).

## Decision
The kernel reports a filter's `SECCOMP_RET_DATA` in `si_errno`. Android's filter traps with
data 0; Firefox and Chromium put a nonzero trap id there. proot (`patches/proot/0007`) passes a
SIGSYS with nonzero data to the guest unchanged and keeps handling data-0 traps as before.
The Firefox content sandbox stays on.

## Consequences
- Firefox tabs work in the x86_64 simulation without the Android filter, and the content
  processes no longer crash with it. `tests/sigsys/guest-filter.c` (in `ci/sigsys-sim.sh` and
  `ci/arm64-vm.sh`) checks that a guest filter's traps reach the guest's handler; it fails
  without the patch.
- No cost on the hot path: one extra comparison on a SIGSYS stop.
- Remaining case, x86_64 simulation only: if the guest's SIGSYS handler runs without
  `SA_NODEFER` (Firefox's does) and issues a syscall that Android's filter also traps, that
  nested SIGSYS arrives while SIGSYS is blocked. The kernel then resets the guest's SIGSYS
  handler to `SIG_DFL`, and the next guest trap kills the process. In the x86_64 simulation
  Firefox's handler issues `newfstatat` and `sched_getaffinity`, which Android traps on
  x86_64, so a Firefox content process still dies there (signal 31). Android's arm64 filter
  traps only privileged syscalls (`setuid` family, `mount`, `chroot`, `reboot`, …), which these
  handlers do not issue. Fixing the nested case would mean tracing every `rt_sigaction` to force
  `SA_NODEFER` on SIGSYS handlers. That cost is not justified unless a device shows the case.
