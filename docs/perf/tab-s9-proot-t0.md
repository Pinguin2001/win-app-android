# Tab S9: proot T0 baseline (SPEC §7, "T0 baseline recorded")

`burrow-bench` from the M1 test rootfs, run by the app's *Run probes* (Strategy A, fake root,
`--iterations 5000`, unpinned). Device: Galaxy Tab S9 series, kernel 5.15.197-android13.
proot: third_party/proot + patches/proot 0001–0004.

| Op (p50 / p99, µs) | run 1 ([log](../spikes/evidence/m1/tab-s9-run1.txt)) | run 2 ([log](../spikes/evidence/m1/tab-s9-run2.txt)) | desktop proot T0 (x86_64, `ci/proot-hello-sim.sh`) | desktop native |
|---|---|---|---|---|
| `stat` | 129.4 / 171.9 | 124.6 / 196.3 | 15.8–58.8 | 0.5 |
| `open`+`close` | 86.7 / 116.5 | 44.1 / 111.7 | 13.0–37.0 | 0.6 |
| `readlink` | 130.1 / 158.4 | 126.4 / 210.4 | 18.3–69.0 | 0.3 |
| `exec` (50 runs) | 5581 / 7099 | 5208 / 7128 | 3300–5100 | 1070 |

## Reading
- Each translated syscall costs ~125 µs on the tablet. That is several times the desktop T0 cost and
  far from the T1 target of ≤ 4 µs. SPIKE-10 measured the same on desktop: unpinned T0 33.5 µs, but
  8.9 µs with tracer and tracee on one CPU. A tracer and tracee placed on different clusters of the
  Snapdragon 8 Gen 2 (big.LITTLE) likely cost cross-core wake-ups on every stop.
- `open`+`close` halved between the runs with no change to the open path (the runs differ only by
  patch 0004, which acts at startup), so variance between runs is large: these are single unpinned
  runs on a device doing other work.
- Not yet measured on the device: native (no proot) numbers, the same bench with proot and the
  tracee pinned to one core or one cluster (the **CPU placement bench** below measures both), and
  the session-level effect (Plasma cold start, M3).

## CPU placement bench
Home → *CPU placement bench* (measurement only, no behaviour change). For each placement it runs
`burrow-bench` twice: the Android build (`libburrow_bench.so`, no proot, same rootfs files) and
the guest build under proot. Placements: unpinned; each CPU cluster (CPUs of equal
`cpu_capacity`); one core of the fastest multi-core cluster. Pinning uses `/system/bin/taskset`,
whose affinity proot and every guest process inherit. Results: `m1-placement.json`, plus one
`placement …` line per placement in Logs.

Desktop check of the mechanism (x86_64, 4 vCPU, util-linux `taskset`, p50 µs, native → proot):

| Placement | stat | open+close | readlink | exec |
|---|---|---|---|---|
| unpinned | 0.4 → 47.1 | 0.7 → 25.4 | 0.9 → 52.4 | 878 → 1928 |
| one core (mask 1) | 0.4 → **13.5** | 0.8 → **7.6** | 1.0 → **15.7** | 766 → **964** |
| two cores (mask 3) | 0.4 → 45.9 | 0.7 → 24.6 | 1.0 → 52.2 | 763 → 1600 |

On the desktop, sharing one core makes proot's translated syscalls 3.5× cheaper; two cores do
not help. The tracer and the tracee alternate strictly (ptrace stops), so on one core each
hand-over is a context switch instead of a cross-core wake-up. Whether this holds on the Tab S9's
clusters is what the device run answers.

