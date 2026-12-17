# M3 device findings: what Android does to a Linux desktop under proot

Status: living document, M3 (Plasma on proot). Last update 2026-12-17 (Tab S9 run 9).

This report collects what the M3 device runs on the Galaxy Tab S9 (and the Pixel 9 for run 4)
showed. Each finding has the same parts: the symptom on the device, the root cause, how it was
reproduced without a device, the fix, the tests that guard it, and what is still left.
Decisions live in the ADRs named here. Step-by-step results and device steps live in
[progress.md](../progress.md).

Most findings come from three Android properties that a normal Linux desktop never meets:

1. **The app's SELinux domain** (`untrusted_app`) refuses some kernel interfaces outright,
   such as the uevent netlink socket.
2. **App data is mounted `nosuid`**, and Android's installer path drops setuid/setgid bits.
3. **Zygote's seccomp filter** traps syscalls outside Android's app allowlist with
   `SECCOMP_RET_TRAP` (SIGSYS). proot has to emulate them (SPEC §6.3.1), and the signal that
   carries each trap has side effects of its own (findings 6 and 7).

---

## 1. Android denies the uevent netlink socket, and stock KWin dereferences null

**Symptom (runs 1–3):** no panel. `kwin_wayland` died about 0.4 s after start, then of SIGSEGV
during Qt setup. Run 3's backtrace had `pc` in `KWin::UdevMonitor::fd()` called from
`GpuManager::GpuManager()` ([log](evidence/m3/tab-s9-run3.txt)).

**Cause:** `socket(AF_NETLINK, *, NETLINK_KOBJECT_UEVENT)` fails with EACCES for apps (SELinux).
libudev returns no monitor, and KWin 6.7.4 uses it without a check.

**Reproduction:** `tests/sigsys/sigsys-sim.c` now refuses that socket with EACCES, like Android,
so both desktop simulations see the same refusal.

**Fix:** Plasma 6.8 from the snapshot's experimental suite, with Burrow's KWin
(`patches/kwin/0001` tolerates a null monitor and logs "No udev monitor, GPU hotplug is
disabled"; [ADR-0010](../adr/0010-plasma-6.8-from-experimental.md)).

**What else notices:** only KWin (patched) and Solid's UdevQt ("unable to create udev monitor
connection", handled). Nothing else in the session crashed. So device hotplug inside the
guest does not work, which a phone does not need.

**Side finding:** KWin 6.8's GL path dlopens `libGLESv2.so.2`, which the 6.7.4 QPainter image
never loaded. `libgles2` is now in `rootfs/packages.txt`.

## 2. Clicks on KWin's overlay panel went to the desktop

**Symptom:** with the patched KWin the panel sits on an overlay subsurface (ADR-0005). Clicking
the launcher did nothing; the click reached the desktop behind it.

**Cause:** moving onto a subsurface produces only `wl_pointer.enter`. KWin's nested Wayland
backend takes pointer positions only from `wl_pointer.motion`, so it still believed the pointer
was over the desktop.

**Fix (host compositor):** a `motion` right after every `enter`, and the pointer focus is
picked again before a button or scroll event when the surface under a still pointer changed
(`rust/burrow-compositor/src/input.rs`). Test:
`entering_a_subsurface_sends_motion_and_a_click_after_it_unmaps_reaches_the_parent`.

## 3. The keyboard layout was en_US inside Plasma

**Symptom (run 4):** a German keyboard typed US characters; `ä` did not work.

**Cause:** nested KWin compiles its own xkb keymap from `kxkbrc` and ignores the keymap the
host compositor sends.

**Fix:** the app reads the attached physical keyboard's layout and passes
`BURROW_XKB_LAYOUT`/`BURROW_XKB_VARIANT` (checked against `[a-z0-9_-]{1,32}`).
`session-start` writes them to `kxkbrc`, only when they changed, because `kwriteconfig6` is
slow under proot. The layout is read at session start, so connect the keyboard before
**Start desktop**. Run 5 confirmed it (German layout works).
Tests: `keyboardLayoutGoesToTheGuestOnlyWhenValid`; sim step "keyboard" (`LayoutList=de`).

## 4. sudo: Android drops setuid bits, so proot must know which files had them

**Symptom (run 4):**
```
sudo: /etc/sudo.conf is owned by uid 1000, should be 0
sudo: /usr/bin/sudo must be owned by uid 0 and have the setuid bit set
```

**Cause:** proot's fake root (`fake_id0`) makes an exec of a setuid file pretend root by
looking at the file's mode. In run 5 the extractor kept the bits, yet `ls -l` on the tablet
showed `/usr/bin/sudo` as `-r-xr-xr-x`: Android drops them on app data.

**Fix ([ADR-0011](../adr/0011-keep-setuid-bits-for-sudo.md)):** the installer writes the
image's setuid/setgid files to `setid.list` beside the rootfs (`"<octal bits> /path"`). The
runtime passes it as `PROOT_BURROW_SETID_LIST`, and `patches/proot/0006` ORs the listed bits
into the mode it checks at `execve`. The cost is one lookup in a 12-entry list per exec.

**Limits:** packages installed later with setuid files are not in the list, so those files run
without root. `ls -l` still shows no `s` (cosmetic).

## 5. The CI image had no setuid files at all

**Symptom (run 6):** the same sudo error with the run 6 APK. The install log said
`"setidFiles":0`, so the list was empty.

**Cause:** GitHub Actions builds the image as a normal user. After mmdebstrap,
`rootfs/mmdebstrap.sh --chown-to-caller` ran `chown -R` on the root-owned tree, and `chown`
clears S_ISUID/S_ISGID. The tarball packed afterwards had none. Local builds run as root and
skipped that step, which is why the simulation passed.

**Reproduction:** the old command as a non-root caller turned 4755/2755 into 755.

**Fix:** the chown step records `find -perm /6000` before the chown and restores the modes
afterwards. `rootfs/build.sh` now fails if `/usr/bin/sudo` has no setuid bit. The run 7 image
(rootfs run 50023241474) has 12 setuid/setgid files. **Run 7: sudo works on the Tab S9,
including `sudo apt install sl firefox-esr`.**

**Lesson:** a simulation that builds its own image as root missed a CI-only cause. The build
now asserts the property the device depends on instead of trusting the pipeline.

## 6. Firefox tabs crashed: proot swallowed Firefox's own seccomp traps

**Symptom (run 7):** "Gah. Your tab just crashed" in a loop. Content processes
`exited on signal 11` ([screenshot](evidence/m3/tab-s9-run7-firefox-tab-crash.jpg)).
`MOZ_DISABLE_CONTENT_SANDBOX=1 firefox-esr` worked.

**Cause:** Firefox's content sandbox installs its own seccomp-bpf filter. It traps
`openat`, `newfstatat`, `sched_getaffinity` and others with `SECCOMP_RET_TRAP`, and Firefox's
own SIGSYS handler forwards them, for example file access to the parent process (the
"broker"). proot treated *every* seccomp SIGSYS as Android's: it emulated the syscall and
suppressed the signal. Firefox's handler never ran, and the content process went on with a
state its sandbox did not expect.

**How the two are told apart:** the kernel reports the filter's `SECCOMP_RET_DATA` in
`si_errno`. Android's filter traps with data 0. Firefox and Chromium put a nonzero trap id
there.

**Reproduction:** Firefox installed into the x86_64 simulation's guest and run headless
(`--screenshot` of a local page) under proot. proot's log showed `burrow-sigsys: openat in
firefox-esr` even *without* the Android filter: proot was handling Firefox's traps.

**Fix:** `patches/proot/0007` passes a SIGSYS with nonzero data to the guest unchanged
([ADR-0012](../adr/0012-guest-seccomp-traps-go-to-the-guest.md); SPEC §6.3.1 step 1).
Test: `tests/sigsys/guest-filter.c` (in `ci/sigsys-sim.sh` and `ci/arm64-vm.sh`).

## 7. Firefox content processes died of SIGSYS: Android's traps reset Firefox's handler

**Symptom (run 8):** with 0007, `exited on signal 31` in a loop
([screenshot](evidence/m3/tab-s9-run8-firefox-signal31.jpg)). I had expected this case only in
the x86_64 simulation, and that was wrong.

**Cause, in kernel terms:** a seccomp SIGSYS is a *forced* signal
(`force_sig_seccomp()` → `force_sig_info_to_task()`). If the target thread has the signal
blocked, the kernel unblocks it **and resets the process's action to `SIG_DFL`**. glibc's
`start_thread()` runs every new thread with all signals blocked until it restores the
caller's mask. Before that it calls `set_robust_list(2)`, which Android's arm64 filter traps.
So **every thread a process creates resets its SIGSYS handler**. proot handles the
`set_robust_list` trap correctly, but the handler is already gone. The next trap of
Firefox's own filter then hits `SIG_DFL` and kills the process. The same happens to a
SIGSYS handler without `SA_NODEFER` that itself makes a syscall Android traps.

**Reproduction:** a 30-line program with its own filter (`getppid` → TRAP|7) and handler.
Under the Android filter it survives its first trap, creates one thread, and dies with
"Bad system call" on the next. Without the Android filter it works.

**Options considered:** turn the browser sandbox off (environment variable, no proot
change, but tabs no longer isolated from each other), or repair the handler in proot. The
owner chose the proot fix.

**Fix (`patches/proot/0008`):**
- proot's seccomp filter traces `rt_sigaction(2)` only when arg0 == SIGSYS: four BPF
  statements at the end of each architecture section. Other signals never stop.
- The recorded action (raw 32-byte kernel `sigaction`, x86_64 and arm64 layout) is shared
  between tracees exactly like handlers are: by reference with `CLONE_SIGHAND`, copied
  otherwise, dropped at `execve`.
- At the signal-delivery-stop of a guest-filter SIGSYS, if `/proc/<pid>/status` says SIGSYS is
  no longer caught, proot suppresses the signal and runs
  `rt_sigaction(SIGSYS, <recorded>, NULL, 8)` in the tracee in place of the trapped syscall
  (the `sigaction` struct is written below the stack pointer, past the red zone). At that
  call's exit it restores the trapped syscall's registers with the instruction pointer back
  on the syscall instruction. The guest re-issues the syscall, it traps again, and the signal
  reaches the restored handler.

**Tests:** `guest-filter.c` now creates a thread between its traps. With 0007 alone it dies of
signal 31, the device's symptom, and with 0008 it passes: `ci/sigsys-sim.sh` (x86_64) and
`ci/arm64-vm.sh` on arm64 kernels 7.3 and 5.15 (the Tab S9's series), three repeat runs. The
verbose arm64 log shows "the guest's SIGSYS handler was reset, re-installing it". Firefox
renders with its sandbox on under the simulated Android filter.

**Result (run 9):** **Firefox works on the Tab S9 with its content sandbox on**
([screenshot](evidence/m3/tab-s9-run9-firefox-sandbox-on.jpg)). The same applies to
Chromium-based browsers and any other program that handles its own SIGSYS.

**Cost:** nothing on the syscall hot path. BPF does one more comparison per untraced syscall
(kernel-side, nanoseconds). There is one stop per `rt_sigaction(SIGSYS)` and one
`/proc/<pid>/status` read per guest-filter trap, only in processes that installed a SIGSYS
handler. plasma-proot-sim warm: SessionReady 4.2 / 4.4 s and panel 9.9 / 10.2 s (before:
4.5 / 9.9 s).

**Limits:** 32-bit guests (arm32 on arm64) are not repaired: their `sigaction` layout differs.

## 8. Test-infrastructure findings

- **`ci/arm64-vm.sh` reused a stale proot.** It rebuilt proot only when the binary was
  missing, so the first 0007 VM run tested an old build and "failed". It now rebuilds when the
  submodule commit or any patch changes (`build/arm64-vm/proot.stamp`).
- **One unexplained VM stall.** The first 0008 run on kernel 7.3 printed the kernel banner and
  then nothing for 25 minutes at ~3 % CPU, while the host was busy building the APK. The same
  proot build then passed a debug run with per-step timeouts and three full runs on both
  kernels. The cause is not known; if a device ever hangs in proot, this is the first
  thing to revisit.
- **The simulation's guest helper.** Running one command in the sim's guest with the exact
  session argv (`build/plasma-proot-sim/session.cmd.json`), the Android filter inserted before
  `/usr/bin/env`, root or uid 1000, and the proxy CA bound in made it possible to `apt install`
  Firefox into the guest and bisect (filter on/off, sandbox on/off) in minutes. It should
  become a script in `ci/` if more guest-app issues come up.

## 9. Seen in the session log, not acted on yet

Taken from the Tab S9 run 6 session log (Plasma 6.8 desktop, SessionReady at +6.4 s after
proot start, agent start → ready 5.0 s). None of these stops the session:

| Log line | Meaning | Plan |
|---|---|---|
| `Activated service 'org.freedesktop.systemd1' failed` (many) | no systemd user manager; KIO falls back to "legacy forking mode" | expected under proot; could add a stub service to cut the retries |
| `fuse: failed to open /dev/fuse: Permission denied` | xdg-document-portal cannot mount | expected on Android; the document portal is unused |
| `Failed to connect to PipeWire` (repeating every ~5 s) | no PipeWire in the session | audio is a later milestone (SPEC §11); the repeating retry costs wakeups |
| `Could not register app ID: Unable to open /proc/N/root` | xdg-desktop-portal cannot read another process's `/proc/N/root` | harmless; portal app-ID detection only |
| polkit agent: `Cannot create unix session` | no system bus/logind | expected; sudo is the privilege path |
| `_IceTransmkdir: Owner of /tmp/.ICE-unix should be set to root` | fake-root view of `/tmp` | cosmetic |
| Konsole: `Program to run not set`, `getpwuid_r returned error : 0`, "Could not find '', starting '/bin/bash'" | Konsole's profile has no command, and the passwd lookup for the shell failed | to look at: `getpwuid_r` for uid 1000 should succeed in the image |
| `burrow-sigsys: shmget/shmat/... in Xwayland` | SysV shm emulated by proot's sysvipc extension | expected (`--sysvipc`) |

## 10. Freezing a traced session: SIGSTOP per thread, tracer first

Found while building the Frozen state (SPEC §6.13), in `ci/plasma-proot-sim.sh`, not on a device.

- **Symptom.** The first version sent one `SIGSTOP` to proot and one to each guest process. Guest CPU ticks still rose during the freeze ("guest CPU ticks went from 748 to 749").
- **Cause.** proot attaches with `PTRACE_ATTACH`/`TRACEME`, not `PTRACE_SEIZE`. For a tracee, a process-directed `SIGSTOP` is picked up by one thread, which enters a signal-delivery tracing stop and waits for the tracer. The group stop that would stop the other threads only happens once the tracer resumes that thread with the signal. With proot itself stopped, that never happens, so the other threads of KWin, plasmashell and the rest keep running.
- **Fix** (`rust/burrow-runtime/src/freeze.rs`):
  1. Stop proot first, so it cannot react to the guests' stops.
  2. Find the guest processes by real parent pid in `/proc`. proot's fake pids only exist inside the guest.
  3. Send `SIGSTOP` to every thread with `tgkill`, in two passes, to catch threads created during the first pass.
  4. Thaw in the reverse order: `SIGCONT` the guests, then proot. Re-send `SIGCONT` to any task still in `T`, up to 5 × 40 ms.
- **Result.** The sim's freeze step: 19 guest processes stopped, 0 CPU ticks in 3 s, and after the thaw the launcher still toggles. KWin and Plasma survive because the host compositor sends no frame callbacks while hidden and buffers no input.
- **Android note.** `java.lang.Process.pid()` needs API 37.2, which is above minSdk 37. The app finds proot's pid as the new child in `/proc` instead (`ChildProcesses`).
