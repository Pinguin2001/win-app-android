# Base-image bake-off (O3): Debian testing vs Alpine stable vs Arch

`ci/bakeoff.sh` builds the same desktop package set ([packages.txt](packages.txt)) on each base,
then measures inside one runner container. The runner plays the Android side: a headless
sway as the host compositor, plus Burrow's patched proot.

| Measurement | How |
|---|---|
| Size | `docker export` of each distro image: raw bytes and `zstd -19` |
| Fractional scale | [scale.sh](scale.sh): SPIKE-6 check at host scale 1.5 and 1.75, rotation and freeform |
| Session start | [session.sh](session.sh) + [measure.py](measure.py): nested `kwin_wayland` + `plasmashell` (Tier S, `QT_QUICK_BACKEND=software`). Run natively (`chroot`) and under proot (`--sysvipc -0`), one warm-up and 3 measured runs each. "Ready" = the first 3 s window after `plasmashell` starts in which the whole container uses < 3 % of one CPU. Reports wall time and container CPU time (cgroup `cpu.stat`, so short-lived helpers count) |
| Path syscalls | One native run under `strace -f -c -e trace=%file,readlink,readlinkat`, 90 s window: what proot must translate during startup |

## Limits
- **x86_64 only.** The sandbox has no arm64 emulation, and arm64 Docker images could not be pulled. Relative results (sizes, syscall counts, proot overhead) carry over to arm64; absolute times do not.
- **Versions differ.** Debian testing has KWin 6.7.4; Alpine 3.25 and Arch have 6.8.4. Part of any difference is the Plasma version, not the distro.
- **Arch Linux ARM** is a separate project from Arch (x86_64). It ships the same Plasma version, checked on its mirror, but its build flags may differ.
- Musl's allocator cost and glibc's library-search probing are both included in the session numbers. They are not isolated.

## Run
```
BAKEOFF_EXTRA_CA=/path/to/proxy-ca.crt ci/bakeoff.sh   # the CA only behind a TLS-intercepting proxy
```
Results: `build/bakeoff/results/` (summary.md, per-run JSON, screenshots).
