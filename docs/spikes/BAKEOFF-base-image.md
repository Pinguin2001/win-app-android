# Base-image bake-off: Debian testing vs Alpine vs Arch (input to O3 / ADR-0003)

- **Date:** 2026-12-15
- **Harness:** `ci/bakeoff.sh` and `tests/bakeoff/` (method and limits: `tests/bakeoff/README.md`)
- **Evidence:** [`evidence/bakeoff/`](evidence/bakeoff/) (`summary.md` is the generated table)
- **Scope:** x86_64 containers on the cloud sandbox. The same desktop package set is installed on each base (`tests/bakeoff/packages.txt`). The host is headless sway with the pixman renderer, so it offers no linux-dmabuf, like Burrow's host compositor under proot. proot is the Burrow build (`--sysvipc`), measured under ptrace. Native means a chroot. CPU is cgroup time for the whole container, host compositor included.

## Results

| | Debian testing (forky) | Alpine 3.25 | Arch |
|---|---|---|---|
| KWin | 6.7.4 | 6.8.4 | 6.8.4 |
| rootfs installed / zstd -19 (MiB) | **1752 / 482** | 1953 / 567 | 3341 / 1240 |
| fractional scale 1.5 and 1.75 | **ok** | fails (KWin 6.8 does not start compositing) | fails (same) |
| Plasma session start, native: wall / CPU | 4.4 s / 2.3 s | n/a, see finding 1 | n/a |
| Plasma session start, proot: wall / CPU | 5.2 s / 4.3 s (1.90× CPU) | n/a | n/a |
| Apps start (Konsole + Dolphin + Kate), native: wall / CPU | **0.30 s / 0.75 s** | 0.51 s / 1.44 s | 0.30 s / 0.93 s |
| Apps start, proot: wall / CPU | **0.81 s / 1.57 s** | 1.11 s / 2.62 s | 1.10 s / 2.32 s |
| proot CPU overhead (apps) | 2.09× | 1.82× | 2.49× |
| path syscalls during apps start (strace) | **18.5 k** | 23.3 k | 23.2 k |

Medians of 3 measured runs after one warm-up. The run-to-run spread is about ±10 % (raw JSON lines in the evidence files).

## Findings

1. **KWin 6.8 removed QPainter compositing.** Its nested Wayland backend only offers OpenGL, and only with a linux-dmabuf host and a DRM render device (or `/dev/udmabuf`). An Android app has neither.
   - Unpatched KWin 6.8 therefore logs "Configured compositor not supported by Platform … We are going to quit KWin now" and leaves a blank 1024×768 output (screenshots `shot-*-native-plasma-blank.png`).
   - Tier S as written in SPEC §6.7 (`KWIN_COMPOSE=Q`) **does not exist from 6.8 on.**
   - This hits every base as soon as it moves to 6.8, Debian included. It is the reason for the KWin patch in ADR-0005.
2. **Debian is the lightest base.** It has the smallest image: 15 % smaller than Alpine compressed, 61 % smaller than Arch. It also has the lowest CPU and the fewest path syscalls in the comparable (apps) workload.
3. **Alpine (musl) is not lighter at runtime.** Natively, the same apps use about 1.9× the CPU of Debian. Likely causes:
   - musl's allocator and `memcpy` under Qt;
   - the `open`/`stat` pattern (4.5 k `open` vs Debian's 2 k `openat`).

   The smaller proot ratio (1.82×) comes from the larger native base, not from fewer traps.
4. **Arch's size is mostly packaging.** Arch does not split headers, docs, translations or optional features into separate packages, and its hard dependencies include much that Debian makes Recommends. Trimming that would be Burrow work that Debian's packaging already does. Arch Linux ARM is also a separate project from Arch, with its own lag and signing.
5. **Confounder:** Alpine's and Arch's packages pull in `xdg-desktop-portal` (+ gtk/kde backends), which D-Bus activates at app start. Debian, installed without Recommends, has no portal.
   - Part of the CPU and syscall gap (roughly the portal's own start) is this.
   - It does not explain the native ~1.9× on Alpine, and it does not change the size ranking.
   - A portal-free rerun is queued (`docs/progress.md`).

## Conclusion
Stay on Debian, as proposed in ADR-0003, now with measurements behind it. A base change would buy nothing in speed and cost size. The KWin version question is separate: from 6.8 on, Burrow carries a KWin patch whatever the base (ADR-0005).
