# ADR-0010: Plasma 6.8 from the snapshot's experimental suite, with Burrow's KWin

- Status: accepted (2026-12-16)
- Amends: ADR-0003 (base image), SPEC §6.5; implements ADR-0005 in the image

## Context
- M3 started with stock KWin 6.7.4 from testing (the owner's choice), to get Plasma on the
  device before patching KWin.
- On the Galaxy Tab S9, stock 6.7.4 crashes at startup, before its first frame (runs 2 and 3,
  `docs/spikes/evidence/m3/tab-s9-run2.txt`, `tab-s9-run3.txt`):
  - Android's SELinux policy denies apps the kobject-uevent netlink socket, so KWin's udev
    monitor is null.
  - `GpuManager`'s constructor calls `UdevMonitor::fd()` on it without a check → SIGSEGV.
  - `kwin_wayland_wrapper` restarts it ten times, then the session ends.
- Desktop Linux allows the socket, so neither desktop sim saw the crash.
- Burrow's KWin 6.8 patch (ADR-0005, `patches/kwin/0001`) already tolerates a missing udev
  monitor. It also brings surfaceless GL and overlay layers.
- The snapshot (20261215T000000Z) has Plasma 6.8.4 only in **experimental**. Testing has
  Plasma 6.7.4, Frameworks 6.32 and Qt 6.11.2. Plasma 6.8.4 builds and runs against testing's
  Frameworks and Qt.
- The owner chose to go to patched 6.8 at once, rather than patch and rebuild 6.7.4.

## Decision
- **Full profile only:** the image adds the snapshot's experimental suite to its sources.
  `rootfs/apt/pin-plasma-6.8.sh` pins the experimental binaries whose version is 6.8.x or
  4:6.8.x at priority 990. The rest of experimental stays at priority 1, so Qt, Frameworks
  and apps still come from testing.
  - apt 3.3 rejects `Pin: version` ("Did not understand pin type version"), so the script
    lists the packages by name from the experimental index.
  - The pin file stays in the image, so `apt upgrade` inside the guest keeps the set
    consistent.
- **Burrow's KWin:** `rootfs/debian/build-kwin-deb.sh` builds Debian's own `kwin 4:6.8.4-1`
  source package with `patches/kwin/*.patch` added to its quilt series. It adds the marker
  `/usr/share/burrow/kwin-surfaceless` (session-start then sets `BURROW_KWIN_SURFACELESS=1`).
  The version is `4:6.8.4-1+burrow1`, so apt prefers it over Debian's build.
  - The image installs kwin-common, kwin-data, kwin-wayland and libkwin6 with `--deb`. CI
    builds them on the same runner architecture as the image and caches them by a hash of the
    version, snapshot, patches and script.
- **Desktop sims:** `tests/sigsys/sigsys-sim.c` refuses `socket(AF_NETLINK, *,
  NETLINK_KOBJECT_UEVENT)` with EACCES, as Android does. Every desktop run under the Android
  filter now sees the device's udev situation.
- **Skipped:** the device milestone for stock 6.7.4. Stock KWin 6.7.4 cannot run on Android
  apps' SELinux policy.

## Consequences
- The image depends on experimental's Plasma 6.8.4 binaries at the snapshot. A snapshot move
  must re-check that the 6.8 set is complete and installable. The pin script fails if
  experimental has no 6.8 packages.
- A Plasma release in testing (6.8 migrating) makes the experimental source unnecessary. The
  pin then matches testing's versions too and is harmless until it is removed.
- KWin is now built by Burrow. Each new Debian KWin upload means rebasing `patches/kwin` and
  bumping the version in `build-kwin-deb.sh`.
- KWin 6.7 fractional scaling (SPIKE-6) still holds for 6.8.
