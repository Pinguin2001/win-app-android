| | debian | alpine | arch |
|---|---|---|---|
| KWin | 4:6.7.4-3 | 6.8.4-r2 | 6.8.4-1 |
| rootfs installed (MiB, x86_64) | 1752 | 1953 | 3341 |
| rootfs zstd -19 (MiB) | 482 | 567 | 1240 |
| fractional scale (1.5, 1.75) | 1.5:ok 1.75:ok | 1.5:FAIL 1.75:FAIL | 1.5:FAIL 1.75:FAIL |
| **Plasma session (nested KWin + plasmashell)** |  |  |  |
| native: ready, wall s (median) | 4.42 | n/a: KWin 6.8 has no QPainter | n/a: KWin 6.8 has no QPainter |
| native: ready, CPU s (median) | 2.23 | n/a: KWin 6.8 has no QPainter | n/a: KWin 6.8 has no QPainter |
| proot: ready, wall s (median) | 6.43 | n/a: KWin 6.8 has no QPainter | n/a: KWin 6.8 has no QPainter |
| proot: ready, CPU s (median) | 4.22 | n/a: KWin 6.8 has no QPainter | n/a: KWin 6.8 has no QPainter |
| proot CPU overhead (proot / native) | 1.89× | — | — |
| path syscalls during startup (native, strace) | 33558 | — | — |
| &nbsp;&nbsp;newfstatat | 11401 | 0 | 0 |
| &nbsp;&nbsp;readlink | 6167 | 0 | 0 |
| &nbsp;&nbsp;statx | 5961 | 0 | 0 |
| &nbsp;&nbsp;access | 5080 | 0 | 0 |
| &nbsp;&nbsp;openat | 4358 | 0 | 0 |
| &nbsp;&nbsp;mkdir | 198 | 0 | 0 |
| **Apps (Konsole + Dolphin + Kate on the host, no KWin)** |  |  |  |
| native: ready, wall s (median) | 0.30 | 0.51 | 0.30 |
| native: ready, CPU s (median) | 0.75 | 1.44 | 0.93 |
| proot: ready, wall s (median) | 0.81 | 1.11 | 1.10 |
| proot: ready, CPU s (median) | 1.57 | 2.62 | 2.32 |
| proot CPU overhead (proot / native) | 2.09× | 1.82× | 2.49× |
| path syscalls during startup (native, strace) | 18535 | 23312 | 23248 |
| &nbsp;&nbsp;access | 9644 | 9933 | 10021 |
| &nbsp;&nbsp;open | 0 | 4531 | 0 |
| &nbsp;&nbsp;statx | 3537 | 4229 | 4227 |
| &nbsp;&nbsp;openat | 2028 | 50 | 3725 |
| &nbsp;&nbsp;readlink | 2545 | 3166 | 3081 |
| &nbsp;&nbsp;newfstatat | 557 | 5 | 1917 |

| Plasma session | Debian KWin 6.7, QPainter | Arch KWin 6.8 patched, GL on llvmpipe | Arch KWin 6.8 patched, GL on Zink/lavapipe |
|---|---|---|---|
| native: ready, wall s (median) | 4.42 | 1.51 | 3.72 |
| native: ready, CPU s (median) | 2.23 | 2.01 | 2.25 |
| proot: ready, wall s (median) | 6.43 | 6.12 (3/5 ok) | 6.03 |
| proot: ready, CPU s (median) | 4.22 | 4.32 (3/5 ok) | 4.37 |
| fractional scale (1.5, 1.75) | 1.5:ok 1.75:ok | 1.5:ok 1.75:ok | 1.5:ok 1.75:ok |
| steady scrolling Konsole: KWin CPU (% of a core, median) | 3 % | 18 % | 20 % |
| &nbsp;&nbsp;host (sway, pixman) CPU | 0 % | 0 % | 0 % |
