# SPIKE-10: T1 seccomp user-notification translator

**Status:** feature set works on desktop Linux. The speed gate is met only with `SECCOMP_USER_NOTIF_FD_SYNC_WAKE_UP` (Linux ≥ 6.6) or with CPU co-location. **Device kernels and numbers pending** ([DEVICE-RUN.md](DEVICE-RUN.md)). OPEN is allowed for M0.

## Question
- Do the Tab S9 and Pixel 9 kernels and SELinux policy allow what T1 needs?
  - `SECCOMP_FILTER_FLAG_NEW_LISTENER`;
  - `NOTIF_ADDFD` + `FLAG_SEND`;
  - `pidfd_getfd`;
  - `process_vm_readv`/`writev`.
- What speedup does T1 give over T0 (proot)?

## Method
[`tests/t1/unotif-bench.c`](../../tests/t1/unotif-bench.c), with no dependencies, builds against glibc and bionic.
- `probe`: checks each feature plus sync wake-up, and prints the page size.
- `native N PATH`: N × `newfstatat` and `openat`+`close`. Running it under proot gives the T0 number.
- `t1 N PATH`: the child installs a `USER_NOTIF` filter for `newfstatat`/`openat`. A supervisor in the parent translates the path (rootfs prefix) and then:
  - stat: performs `fstatat` and writes the result with `process_vm_writev`;
  - open: opens the file and installs the fd with `ADDFD` + `FLAG_SEND`.

  It checks `ID_VALID`. `BENCH_SYNC=1` sets sync wake-up.
- The spike APK runs `probe`, `native`, T0 (under proot) and T1, unpinned and pinned to the last CPU.

## Results (desktop: Linux 6.18, 4 vCPU, N = 20 000, p50 in µs; [evidence](evidence/spike10/unotif-bench-x86_64.txt))
| | native stat / open | T0 proot | T1 | T1 + sync wake-up |
|---|---|---|---|---|
| unpinned | 0.32 / 0.54 | 33.5 / 34.2 | 18.5 / 34.3 | **6.0 / 6.7** |
| pinned to one CPU | 0.43 / 0.71 | 8.9 / 9.4 | 5.4 / 5.2 | 5.1 / 5.0 |

- Every feature probe passes. A one-round-trip translation (`ADDFD`+`FLAG_SEND`) is functional.
- Gate (§7: T1 p50 stat ≥ 3× better than T0, and ≤ 4 µs):
  - unpinned with sync wake-up: **5.6×**;
  - plain T1: only 1.8×;
  - pinned: 1.7×, because pinning helps T0 just as much.

## Findings
1. **Cross-CPU wake-ups dominate both T0 and T1.**
   - Pinning tracer and tracee to one CPU makes proot **3.7× faster** (33.5 → 8.9 µs).
   - Sync wake-up does the same for T1 without pinning.

   This is a cheap T0 win that M7 must measure on device. Options:
   - per-session affinity of proot and its tracees to one cluster;
   - `sched_setattr` utilization hints;
   - one tracer thread per CPU.

   Pinning everything to *one* CPU would serialize the desktop, so the policy needs care.
2. **Sync wake-up needs Linux ≥ 6.6.** Expected kernels: Tab S9 (Android 13 launch) likely 5.15; Pixel 9 6.1. Unverified; the probe reports it. Without it, T1's gain on device rests on co-location.
3. The kernel ABI is the same across arches, so the desktop prototype carries over to arm64. Only the number of syscall registers differs.

## Decision
Feasibility GO on desktop; the device verdict is pending.
- M7 implements the co-location policy for **T0 first**, because it is measurable and has no kernel dependency.
- T1 is gated on device numbers: the 3× gate against *improved* T0.
- If the device kernels lack sync wake-up and co-located T1 is < 3× faster than co-located T0, T1 stays off (SPEC fallback).
