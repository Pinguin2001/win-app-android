# ADR-0011: proot knows the image's setuid files, so sudo works

- Status: accepted (2026-12-17)
- Amends: SPEC §6.5 (Download: "files keep their permission bits except setuid/setgid")

## Context
- On both devices `sudo` failed in Konsole with "/etc/sudo.conf is owned by uid 1000, should
  be 0" and "/usr/bin/sudo must be owned by uid 0 and have the setuid bit set".
- Every file of the image belongs to the app uid. Under `--change-id=1000:1000`, proot's
  fake_id0 reports those files as owned by the identity the process has, so 1000 for the
  session user.
- fake_id0 already emulates setuid executables: an exec of a file with `S_ISUID` makes the
  process pretend root (euid 0, fake capabilities). The files then look root-owned to it, as
  sudo, PAM and dpkg expect. The extractor dropped the bit, so that emulation never triggered.
- The owner chose "fake-root sudo": the desktop keeps running as `user`, and sudo gives
  pretend root. A Burrow sudo wrapper was the plan. The real Debian sudo turned out to work
  once its setuid bit exists, so no wrapper is needed.

## Decision
- **Run 5 showed that the file bits alone are not enough:** on the Tab S9, `/usr/bin/sudo`
  was `0555` after the install, so Android does not keep them on app data. The emulation
  needs the information from elsewhere:
  - The extractor still keeps `S_ISUID`/`S_ISGID` where the filesystem allows it (desktop,
    and any device that keeps them).
  - It also records every setuid/setgid file of the archive (hard links included).
    `install_rootfs` writes them beside the rootfs as `setid.list`, one
    `<octal mode> /guest/path` per line.
  - `ProotSpec` passes the list as `PROOT_BURROW_SETID_LIST` when it exists.
  - `patches/proot/0006` reads the list once, at the first execve. An exec whose resolved
    guest path is listed gets the same fake identity as a file with the bit.
- fake_id0's existing handling covers the rest:
  - setuid exec → pretend root;
  - a refused audit netlink socket (EACCES from SELinux on Android) → EPROTONOSUPPORT for
    fake root, so sudo and PAM treat audit as not configured.
- Cost: one lookup in a short list (12 entries in the full image) per execve. Nothing per
  stat or open.

## Consequences
- `sudo`, `sudo -u user`, `sudo apt …`, `su` and `passwd` work as on a normal system. The
  session user keeps passwordless sudo (SPEC §7: the user's own sandbox).
- No security change: Android mounts app data `nosuid`, so the kernel ignores the bits. They
  only steer proot's emulation inside the app's own sandbox.
- Images installed before this change have no `setid.list`, so they need a reinstall.
- The image tarball must carry the bits. A non-root build (GitHub Actions) used to lose them
  in `rootfs/mmdebstrap.sh --chown-to-caller`, since `chown` clears setuid/setgid; the
  installer then listed nothing (`setidFiles: 0`, Tab S9 run 6). The chown step now restores
  them, and `rootfs/build.sh` fails if `/usr/bin/sudo` has no setuid bit.
- Packages installed later (`apt`) with setuid files are not in the list. dpkg's chmod
  succeeds for fake root, but the bit is gone on Android, so such a file runs unprivileged.
  The full image's own setuid programs (sudo, su, passwd, mount, …) are listed. Adding
  entries when fake root sets the bit is possible later in the same patch.
- `ls -l` still shows `-r-xr-xr-x` for sudo: stat results are not changed (cosmetic).
- Evidence: `ci/plasma-proot-sim.sh` strips the bits after the install, as Android does, and
  checks `sudo -n id -u` = 0, `sudo -u user` and root-owned `/etc/sudo.conf` as seen by
  sudo. With the list variable removed, sudo fails with the device's error message. A run as an unprivileged host uid (like an app)
  under the Android filter, with proot tracing every syscall, gave clean `sudo id`, `sudo -u
  user id` and `sudo apt-get update` plus a package install, without warnings.
