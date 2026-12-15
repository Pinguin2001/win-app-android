# ADR-0004: Reuse proot's SIGSYS handler; Strategy B redirects ELF opens

- **Status:** Accepted
- **Date:** 2026-12-15

## Context
SPEC §6.3 and §6.3.1 specified:
- a new SIGSYS catch-all handler in proot, with a generated `sigsys_policy.h`;
- Strategy B as interception of `mmap`/`mprotect(PROT_EXEC)` with memfd substitution.

The M0 spikes found:
- **SPIKE-2:** Termux's proot already handles SIGSYS at the signal-delivery-stop (`src/tracee/seccomp.c`). It emulates the important cases, answers `-ENOSYS` by default, suppresses the signal, and lets extensions (`fake_id0`, `sysvipc`) claim syscalls. It survived every blocked syscall for API 35, 36 and main in `ci/sigsys-sim.sh`.
- **SPIKE-1:** substituting at `open()` time is simpler than at `mmap()` time.
  - proot's loader and `ld.so` both open the ELF file before mapping it, so one hook covers the program and its libraries.
  - No fd has to be swapped mid-`mmap`.
  - Data reads of the same file are served from the same memfd copy, which keeps them consistent.

## Decision
1. Burrow keeps upstream's SIGSYS handler. Burrow's additions are patches in `patches/proot/`:
   - first-occurrence logging (`BURROW_SIGSYS_LOG`);
   - the signal-deferral fix (M1);
   - further emulations as on-device logs require them.

   The **reviewed policy** is `ci/sigsys-policy.tsv`. `ci/gen-sigsys-policy.py check` fails CI when a new Android release blocks a syscall that has no reviewed entry, or when an `EXT:` entry names an extension that does not handle it.
2. Strategy B redirects read-only opens of ELF files to `/proc/<proot>/fd/<memfd>`, where each memfd is a sealed, cached copy. Exec permission checks use mode bits instead of `access(X_OK)` on the mount.

## Consequences
- §6.3 and §6.3.1 are updated to describe this.
- With Strategy B, `/proc/self/maps` shows `/memfd:burrow:<name> (deleted)`. Strategy A stays the default wherever its probe passes.
- Fixes that are generic proot bugs (the signal deferral) may be offered to Termux after device testing, following their contribution rules. Burrow does not depend on upstream accepting them.
