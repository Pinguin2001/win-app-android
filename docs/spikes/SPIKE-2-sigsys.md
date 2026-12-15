# SPIKE-2: seccomp-blocked syscalls (SIGSYS)

**Status:** GO. The handler passes `ci/sigsys-sim.sh` for API 35, 36 and main, including the signal checks added in M1 (finding 1), and `ci/arm64-vm.sh` on arm64 kernels 7.3 and 5.15. **Tab S9 (run 1, [evidence](evidence/m1/tab-s9-run1.txt)):** all 110 blocked syscalls handled, no SIGSYS death, `EINTR`/`SA_RESTART` checks pass; the signal race failed 200/200 because of the inherited ART signal mask (finding 6). **Run 2 with the fix ([evidence](evidence/m1/tab-s9-run2.txt)): 0/200, all checks pass as root and as uid 1000.**

## Question
Which syscalls does Android's app seccomp filter trap? Which of them need emulation instead of `-ENOSYS`? Does proot survive every one?

## Method
- **Source of truth:** bionic's `SYSCALLS.TXT`, `SECCOMP_{ALLOWLIST,BLOCKLIST}_{APP,COMMON}.TXT` for `android15-release`, `android16-release` and `main`, vendored in [`third_party/bionic-seccomp/`](../../third_party/bionic-seccomp/) and refreshed by `ci/fetch-bionic-seccomp.sh`.
- [`ci/gen-sigsys-policy.py`](../../ci/gen-sigsys-policy.py):
  - computes the blocked set per API level and architecture;
  - checks every blocked arm64 syscall against the reviewed policy [`ci/sigsys-policy.tsv`](../../ci/sigsys-policy.tsv), which fails CI when a new Android release blocks something unreviewed;
  - emits a C filter for the simulator.
- [`ci/sigsys-sim.sh`](../../ci/sigsys-sim.sh):
  - `tests/sigsys/sigsys-sim.c` installs an Android-equivalent `SECCOMP_RET_TRAP` filter;
  - `tests/sigsys/sigsys-probe.c` then calls **every** blocked syscall under proot, each in a forked child, and also checks that a blocking `accept` is interruptible;
  - this runs for every API level, both plain and with `-0 --sysvipc`.
- [`patches/proot/0001-burrow-log-sigsys.patch`](../../patches/proot/0001-burrow-log-sigsys.patch): `BURROW_SIGSYS_LOG=1` prints `burrow-sigsys: <name> in <exe>` once per pair. This is the on-device data source for a full Plasma session in M3.

## Results
- **Blocked counts:**
  - arm64: API 35 = 110, 36 = 106, main = 109;
  - x86_64 API 36 = 156.

  API 35 → 36 differs in `landlock_*` and `mseal`; 36 → main differs in `landlock_*`.
  `clone3` is **allowed**, so the SPEC candidate list was wrong there.
- **Policy** for the 110 arm64 syscalls:
  - 8 emulated by proot core: `accept`, `chroot`, `mount`, `umount2`, `openat2`, `setgroups`, `setresgid`, `set_robust_list`;
  - 6 by the `fake_id0` extension (`set*id`);
  - 12 by `--sysvipc` (`msg*`/`sem*`/`shm*`);
  - 83 `-ENOSYS`, each reviewed with a note;
  - 1 unused.
- **Simulator** ([evidence](evidence/spike2/sigsys-sim-x86_64.txt)): **0 SIGSYS deaths, 0 other deaths** for every API level and option set. The control run without proot dies of SIGSYS as expected.
- **Termux proot already contains the catch-all handler** that SPEC §6.3.1 asks for (`src/tracee/seccomp.c`):
  - on the SIGSYS signal-delivery-stop it emulates or answers `-ENOSYS`;
  - it suppresses the signal;
  - extensions can claim the syscall (`SIGSYS_OCC`).

  Burrow reuses it instead of writing a new one ([ADR-0004](../adr/0004-proot-sigsys-and-exec-implementation.md)).

## Findings and follow-ups
1. **Signal deferral: M0's diagnosis was wrong; the real bug is narrower and fixed in M1.**
   - **M0 said:** proot holds pending signals until the replacement syscall (`accept` → `accept4`, `select` → `pselect6`) returns, so a blocking `accept()` cannot be interrupted. The simulator reported `SIGNAL-DEFERRED` for `accept` and `select`.
   - **M1 found:** that was a test artifact. The probe armed its timeout with `alarm(2)`, which Android's **x86_64** filter blocks too, so on the desktop simulator the timer never fired. With `setitimer(2)`, upstream proot passes: the replacement exits with `-ERESTARTSYS`, proot restores the original registers, and the guest gets `EINTR` (or, with `SA_RESTART`, re-issues the trapped syscall, which is emulated again).
   - **The real bug:** a signal whose delivery-stop comes *after* proot rewrote the trapped syscall but *before* the replacement is entered was held back until the replacement returned. A stress test (USR1 at a random 0–200 µs point around a trapped `accept`, USR2 50 ms later) held back **141 of 600** signals; natively, none. A second, related flaw: the held signal was not even redelivered at the replacement's exit, only at some later sysexit stop.
   - **Fix:** `patches/proot/0003`. In that window proot cancels the rewrite (restores the trapped syscall's registers with the instruction pointer still on the trap) and delivers the signal; after the handler the guest re-issues its syscall, which is emulated afresh. Held chain signals are redelivered at the replacement's exit. Result: **0 of 600** held back. No cost on the syscall path (only the signal-delivery-stop branch changed).
   - **Tests:** `sigsys-probe` now has an `EINTR` check, an `SA_RESTART` check and a 200-run signal-race check. `ci/sigsys-sim.sh` fails on any held-back signal; unpatched proot fails it (51 of 200 held back).
2. **`--sysvipc` is required** in the proot invocation; otherwise SysV shm (used by X11/Xwayland MIT-SHM and some Qt paths) returns `ENOSYS`. Added to SPEC §6.3.
3. **`rseq`** is blocked. Set `GLIBC_TUNABLES=glibc.pthread.rseq=0` in the session environment so glibc never tries it. Added to Appendix D.
4. **`kcmp`** returns `ENOSYS`. Mesa/Turnip use it to compare fds; verify in M5.
5. **Upstream:** the signal fix (0003) is a genuine proot bug fix. It is kept as a Burrow patch and offered to Termux only after device testing, as their contribution rules require.
6. **Inherited signal mask (Tab S9, M1).** On the device the race check held back **200 of 200** signals and each iteration took ~276 ms: `SIGUSR1` never arrived at all. It was not proot's signal path: the arm64 VMs (`ci/arm64-vm.sh`, kernels 7.3.8 and 5.15.15) pass 0/200. ART blocks `SIGPIPE`, `SIGQUIT` and `SIGUSR1` in every app thread, and `ProcessBuilder` children inherit the mask, so the whole guest ran with them blocked. Starting proot on the desktop with that mask reproduces 200/200 exactly. **Fix:** `patches/proot/0004` clears the inherited mask and ignored dispositions when `PROOT_BURROW_RESET_SIGNALS=1` (always set by `burrow-runtime`); then 0/200. `sigsys-probe` now prints `SigBlk`/`SigIgn` at start and flags `INHERITED-SIGNAL-MASK`; both simulators run proot under the ART mask (`tests/sigsys/art-sigmask.c`).

## Decision
GO. M1 ships the upstream handler plus the logging patch and the signal fixes (0003, 0004), with `--sysvipc` and the rseq tunable. SPIKE-2 stays open only for the on-device `BURROW_SIGSYS_LOG` capture of a full Plasma session (M3).
