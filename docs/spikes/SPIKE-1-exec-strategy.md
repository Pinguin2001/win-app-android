# SPIKE-1: proot exec strategy (A direct / B memfd)

**Status:** GO. **Tab S9 (M1 run 1, [evidence](evidence/m1/tab-s9-run1.txt)): Strategy A works** (dynamic link, `dlopen`, fork+exec, executable mapping of a rootfs file; `hello` in 32 ms). **Strategy B fails there:** proot's loader exits 182 (`FATAL`) after 12–21 ms with no output (runs 1 and 2); cause not known. **B is optional since [ADR-0006](../adr/0006-strategy-b-optional.md):** A is the supported path, B is reopened if a device fails A. Pixel 9 pending.

## Question
At `targetSdk` 37, which exec strategy from SPEC §6.3 lets guest ELF files run on the **Galaxy Tab S9** and the **Pixel 9**?
- **A:** the loader and `ld.so` `mmap(PROT_EXEC)` rootfs files directly.
- **B:** sealed memfd copies.

## Method
1. **Prototype B** as a proot patch: [`patches/proot/0002-burrow-exec-memfd.patch`](../../patches/proot/0002-burrow-exec-memfd.patch). Set `PROOT_BURROW_EXEC_MEMFD=1` to enable it.
   - Read-only `open`/`openat` of an ELF file (magic check) is redirected to `/proc/<proot>/fd/<memfd>`.
   - Each memfd is a `copy_file_range` copy sealed with `F_SEAL_SHRINK|GROW|WRITE|SEAL`.
   - Copies are cached by `(dev, ino, size, mtime)`. Non-ELF files get negative entries.
   - Exec permission checks use mode bits:
     - proot's own `access(X_OK)` pre-check in `execve`;
     - the guest's `access`/`faccessat`/`faccessat2` with `X_OK`.

   A mount or LSM that refuses executable mappings of the rootfs therefore no longer blocks execution.
2. **Simulation** ([`ci/exec-sim.sh`](../../ci/exec-sim.sh), x86_64): the guest rootfs sits on a **`noexec` tmpfs**. `mmap(PROT_EXEC)` of its files then fails with `EPERM`, standing in for an Android denial. The workloads are:
   - `/bin/true`;
   - `bash`;
   - `python3` loading C extension modules and `ctypes`;
   - a 50-exec shell loop;
   - `ldd`.
3. **Device probe:** the spike APK (`exec-probe`) runs under A and B on the device:
   - dynamic link;
   - `dlopen(libm)`;
   - fork+exec;
   - an informational direct `PROT_EXEC` mapping.

   Collect `avc: denied` lines during the run.

## Results (desktop)
| Rootfs mount | Strategy A | Strategy B |
|---|---|---|
| `noexec` | all 5 workloads fail (proot's exec pre-check) | **all 5 pass** |
| exec allowed (cost baseline) | pass | pass; single runs, noisy: exec loop +8–17 %, cold `python3` +20–40 ms |

Two separate guest processes map the **same memfd inode** for libc, so pages are shared ([evidence](evidence/spike1/exec-sim-noexec.txt), [baseline](evidence/spike1/exec-sim-exec-baseline.txt)).

The Android build of proot and the loader (NDK r30, 16 KB aligned) and the probe APK build cleanly. They have **not run on a device yet.**

## Findings
- `noexec` is *stricter* than Android, where the app domain lacks `execute_no_trans` but may usually still map app-data files executable. **Strategy A may well work on both devices.** The device run decides; B is the guaranteed fallback.
- **Compatibility risk with B:** `/proc/self/maps` shows `/memfd:burrow:<name> (deleted)` instead of the rootfs path. Tools that resolve their own libraries through `maps` can misbehave: `ldd` works, but crash handlers and some JITs read `maps`. Mitigation for M1: keep A as the default wherever the probe passes.
- **SPEC change:** B intercepts `open` of ELF files rather than `mmap`/`mprotect` with `PROT_EXEC`. It is simpler, catches the loader's and `ld.so`'s mappings in one place, and needs no fd substitution at `mmap` time. Recorded in [ADR-0004](../adr/0004-proot-sigsys-and-exec-implementation.md).

## Decision
- Strategy B was meant as the guaranteed path. It works in simulation but **not on the Tab S9**. Per ADR-0006 it is now optional and kept as a fallback to diagnose when a device needs it (candidates: opening `/proc/<proot>/fd/<n>` from the tracee, or an SELinux denial on executable memfd mappings; the `exec-probe-trace` output and `avc` lines will tell).
- Active strategy: **A on the Tab S9**; Pixel 9 pending.
- M1 implements both, plus the per-device, per-build probe and cache.
