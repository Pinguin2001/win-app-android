# SPIKE-2: seccomp-blocked syscalls (SIGSYS)

**Status:** GO. The handler passes `ci/sigsys-sim.sh` for API 35, 36 and main. One known issue (signal deferral) has a fix planned for M1. **The on-device log is pending** ([DEVICE-RUN.md](DEVICE-RUN.md)).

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
1. **Signal deferral (bug, fix in M1).**
   - To emulate a trapped syscall, proot rewrites it, e.g. `accept` → `accept4` or `select` → `pselect6`. It restarts the tracee with `restore_original_regs_after_seccomp_event`, which by design *holds pending signals until the replacement syscall returns*.
   - A blocking `accept()`, which arm64 glibc issues as the trapped `accept` syscall, can therefore not be interrupted by SIGALRM, SIGTERM or Ctrl-C until a connection arrives.
   - Fix plan: when the replacement syscall exits with `-ERESTART*`/`-EINTR`, restore the original registers *and* deliver the pending signal. The simulator already reports this as `SIGNAL-DEFERRED`, and M1 turns that into a failure.
2. **`--sysvipc` is required** in the proot invocation; otherwise SysV shm (used by X11/Xwayland MIT-SHM and some Qt paths) returns `ENOSYS`. Added to SPEC §6.3.
3. **`rseq`** is blocked. Set `GLIBC_TUNABLES=glibc.pthread.rseq=0` in the session environment so glibc never tries it. Added to Appendix D.
4. **`kcmp`** returns `ENOSYS`. Mesa/Turnip use it to compare fds; verify in M5.
5. **Upstream:** the deferral fix is a genuine proot bug fix. It is kept as a Burrow patch and offered to Termux only after device testing, as their contribution rules require.

## Decision
GO. M1 ships the upstream handler plus the logging patch and the deferral fix, with `--sysvipc` and the rseq tunable. SPIKE-2 stays open only for the on-device `BURROW_SIGSYS_LOG` capture of a full Plasma session (M3).
