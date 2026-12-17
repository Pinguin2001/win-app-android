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

## Decision, part 2 (run 8)
With 0007 alone, Firefox's content processes died of SIGSYS (signal 31) on the Tab S9. Cause:
glibc's `start_thread()` calls `set_robust_list(2)`, which Android's arm64 filter traps, while
the new thread still blocks every signal. A seccomp SIGSYS is a forced signal, and a forced
signal that arrives blocked makes the kernel reset the process's action to `SIG_DFL`
(`force_sig_info_to_task()`). proot handles that trap, but the guest's handler is gone, so the
next trap of the guest's own filter kills the process. Every program that handles its own
SIGSYS and creates threads is affected (Firefox, Chromium-based browsers). The owner chose to
fix it in proot rather than turn the browser sandbox off.

proot (`patches/proot/0008`) records each process's SIGSYS action. Its seccomp filter traces
`rt_sigaction(2)` only when the signal is SIGSYS (an argument check in the BPF program). The
record is shared like the handlers (`CLONE_SIGHAND`) and dropped at `execve(2)`. When a guest
filter's SIGSYS reaches its signal-delivery-stop and `/proc/<pid>/status` shows SIGSYS no
longer caught, proot suppresses it and runs `rt_sigaction(SIGSYS, <recorded>)` in the tracee
in place of the trapped syscall. It then rewinds the tracee onto its syscall instruction with
the original registers, so the syscall traps again and reaches the restored handler.

## Consequences
- Firefox renders pages with its content sandbox on in the x86_64 simulation, under the
  Android filter (`docs/spikes/evidence/m3/firefox-proot-sim.txt`).
- `tests/sigsys/guest-filter.c` (in `ci/sigsys-sim.sh` and `ci/arm64-vm.sh`) checks that a
  guest filter's traps reach the guest's handler, also after the program created threads. It
  fails without 0007 (traps swallowed) and without 0008 (signal 31).
- Cost: one comparison per SIGSYS stop. The BPF filter runs one more comparison per untraced
  syscall. `rt_sigaction(SIGSYS)` stops, which programs make once or twice. One
  `/proc/<pid>/status` read per guest-filter trap, only in processes that installed a SIGSYS
  handler. Plasma, which installs none, is unaffected (plasma-proot-sim timings unchanged).
- 32-bit guests (arm32 on arm64) are not repaired: their kernel `sigaction` layout differs.
