# ADR-0011: The extractor keeps setuid/setgid bits, so sudo works under proot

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
- The extractor keeps `S_ISUID`/`S_ISGID` on regular files (ELF files stay read-only, e.g.
  `0o4555`). If the filesystem refuses the bits, the file gets its mode without them, and the
  install goes on. `ExtractStats.setid_files` and `setid_dropped` count both cases.
- No proot change. fake_id0's existing handling covers the rest:
  - setuid exec → pretend root;
  - a refused audit netlink socket (EACCES from SELinux on Android) → EPROTONOSUPPORT for
    fake root, so sudo and PAM treat audit as not configured.

## Consequences
- `sudo`, `sudo -u user`, `sudo apt …`, `su` and `passwd` work as on a normal system. The
  session user keeps passwordless sudo (SPEC §7: the user's own sandbox).
- No security change: Android mounts app data `nosuid`, so the kernel ignores the bits. They
  only steer proot's emulation inside the app's own sandbox.
- Images installed before this change lack the bits. They need a reinstall (or
  `chmod u+s /usr/bin/sudo` from a host shell).
- Evidence: `ci/plasma-proot-sim.sh` now checks `sudo -n id -u` = 0, `sudo -u user` and
  root-owned `/etc/sudo.conf` as seen by sudo. A run as an unprivileged host uid (like an app)
  under the Android filter, with proot tracing every syscall, gave clean `sudo id`, `sudo -u
  user id` and `sudo apt-get update` plus a package install, without warnings.
