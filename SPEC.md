# Burrow: KDE Plasma on Android: Technical Specification

> **Codename:** `Burrow` (placeholder; rename freely. The Android application ID is `dev.burrow.desktop`, also a placeholder).
> **Status:** Draft v3 (M0 findings applied, see `docs/spikes/`). This is the single source of truth for implementation.
> **Audience:** Claude Code (implementer) and human reviewers. Read `CLAUDE.md` for working rules.

This document uses the requirement keywords **MUST**, **SHOULD** and **MAY** as in RFC 2119.
Items marked **[SPIKE-n]** rest on assumptions that are not verified yet. They are validated in Milestone 0 before any dependent work starts. See §12.

---

## 1. Summary

Burrow is an Android app (minimum Android 17, API 37; ADR-0007) that runs a full **KDE Plasma 6** desktop on a phone or tablet, with no root and no VNC.

**North star: absolute performance through the thinnest possible layer, with a user experience on par with Samsung's former "Linux on DeX".** The whole Linux desktop lives in one resizable window (or full screen), in DeX, Android desktop windowing or on an external monitor, and behaves like a native desktop app. Every layer between Linux and the display must justify itself with a measured cost (§5, rule 5).

**Primary devices** (both MUST be first-class):

| Device | SoC / GPU | Default path | Fallback |
|---|---|---|---|
| **Samsung Galaxy Tab S9 series** | Snapdragon 8 Gen 2 for Galaxy / **Adreno 740** | **proot + Turnip (zero-copy GPU)**, DeX UX | proot + software rendering |
| **Google Pixel 9 series** | Tensor G4 / **Mali-G715** | **AVF VM** (Android 16+) | **proot** (MUST also work fully) |

It has two interchangeable **runtime backends**:

| Backend | How Linux runs | Availability | Speed |
|---|---|---|---|
| **AVF** | A real Linux kernel in a protected-KVM microVM, through the Android Virtualization Framework (the technology behind Android's built-in "Linux Terminal") | **Android 16+**, arm64 devices that support custom AVF VMs, after a one-time `adb pm grant` (prior art confirms this works) | Native syscalls. The only path where KWin can get a real DRM device (virtio-gpu) |
| **proot** | Debian userland run directly as app processes, with paths and `execve` translated by `proot` (ptrace + seccomp) | **Every** arm64 Android 17+ device. This backend **MUST work**; it is the only option on Samsung tablets | Native CPU code. Only path-related syscalls pay a translation cost, which §6.3.2 keeps small |

Both backends render through one **Burrow host compositor**: a small Wayland compositor inside the app that draws straight to the Android display using `ASurfaceControl` and `AHardwareBuffer`. **KWin runs nested** as its only client and does all window management. The result is a real, unmodified Plasma session (Desktop or Mobile shell, chosen by form factor) with touch, mouse, keyboard, IME, clipboard and audio wired into Android.

---

## 2. Goals and non-goals

### 2.1 Goals
- **G0 (north star):** The fastest possible Linux desktop on the device, with the thinnest possible layer between Linux and the hardware, and a Linux-on-DeX-grade UX.
- **G1:** Boot to a working Plasma 6 desktop on any arm64 Android 17+ device without root. **proot is mandatory, not a fallback of last resort:** it is the default on the Galaxy Tab S9 and must pass the same acceptance tests on the Pixel 9.
- **G2:** Use the fastest path each device supports (AVF over proot; GPU over software), picked automatically by a capability probe, with a manual override.
- **G3:** No VNC or RDP anywhere. Pixels reach SurfaceFlinger through a native Wayland pipeline.
- **G4:** Feel native: touch, stylus, hardware keyboard and mouse, Android IME, clipboard, audio out and in, open-URL-in-Android, rotation, resizing, external displays.
- **G5:** Convergence: Plasma Mobile on phones, Plasma Desktop on tablets, foldables (unfolded) and external monitors.
- **G6:** Small app: APK ≤ 30 MB. The guest image is downloaded and verified on first run.
- **G7:** Survive the Activity going away. The session lives in a foreground service and the UI re-attaches.
- **G8:** The guest stays a normal Debian system. `apt install` works, and users can add software.
- **G9:** DeX-grade desktop UX (§6.15). This means:
  - the desktop in one resizable window, with smooth live resize;
  - mouse right-click never acts as Android Back;
  - Meta and Alt+Tab go to Plasma;
  - drag-and-drop, clipboard and file sharing with Android;
  - the session survives DeX on/off and display changes.

### 2.2 Non-goals (v1)
- 32-bit ARM or x86 Android devices. **arm64-v8a only.**
- Running x86 Linux binaries (FEX/box64 may come later, see §14).
- Root, chroot, Magisk modules or a custom kernel.
- Google Play distribution. Downloading executable code conflicts with Play policy, so Burrow targets GitHub Releases and F-Droid.
- Desktop environments other than Plasma. The architecture does not prevent them, but they are not tested.
- "Rootless" mode, where each Linux window becomes its own Android window. Listed in §14 as future work.
- Running Android apps inside the Linux desktop.

---

## 3. Glossary

| Term | Meaning |
|---|---|
| **Host** | The Android side: the app process and its native code. |
| **Guest** | The Linux side: the Debian userland (proot) or the VM (AVF). |
| **Host compositor** | Burrow's own Wayland server, running in the app process. |
| **Nested KWin** | `kwin_wayland` running as a Wayland *client* of the host compositor, using its `wayland` backend. |
| **Agent** | `burrow-agent`, a small Rust daemon inside the guest session that bridges clipboard, IME, audio, URLs and lifecycle. |
| **Control channel** | The framed RPC link between host and agent: a Unix socket (proot) or vsock (AVF). |
| **Tier S / G1 / G2** | Graphics tiers, see §6.7. |
| **AHB** | `AHardwareBuffer`. |

---

## 4. Target platform

| Item | Requirement |
|---|---|
| `minSdk` | **37** (Android 17, ADR-0007). Both backends run on every supported release; AVF additionally needs device support and the one-time grant (ADR-0001). |
| `targetSdk` / `compileSdk` | The latest stable API level when implementation starts (≥ 36). Pin it in `libs.versions.toml`. |
| ABI | `arm64-v8a` only. An `x86_64` build of host-side Rust crates exists **only** for CI and tests, never shipped. |
| Page size | MUST work on **4 KB and 16 KB** page-size kernels. Every host `.so` and executable is linked with `-Wl,-z,max-page-size=16384`. Use NDK r28+, whose defaults already do this. Guest binaries: see [SPIKE-5]. |
| RAM | 6 GB+ recommended. On < 4 GB the app warns and suggests Plasma Mobile with lighter defaults. |
| Storage | ~3.5 GB free for the base install (download plus extracted rootfs, then the download is deleted). |
| Primary devices | **(P1) Samsung Galaxy Tab S9 series:** Snapdragon 8 Gen 2 for Galaxy, Adreno 740, Android 17, tested in tablet mode **and Samsung DeX**, with a keyboard, mouse and S Pen. **(P2) Google Pixel 9 series:** Tensor G4, Mali-G715, Android 17, tested on **AVF and proot**, plus an external USB-C monitor. Every milestone's acceptance criteria are checked on both. |
| Secondary devices | A MediaTek Dimensity 9x00 device (Mali/Immortalis); any other Snapdragon 8-series device. Best effort; these must not regress. |

---

## 5. Architecture overview

```
┌──────────────────────────────── Android app process (uid u0_aXXX) ──────────────────────────────┐
│                                                                                                  │
│  Kotlin / Compose UI                     SessionService (foreground service, specialUse)         │
│  ├─ Onboarding & capability report       ├─ RuntimeManager ─┬─ ProotRuntime                       │
│  ├─ Image manager (download/verify)      │                  └─ AvfRuntime                         │
│  ├─ Settings                             ├─ owns the native session (JNI)                         │
│  └─ DesktopActivity (SurfaceView) ──┐    └─ notification (stop / open / show IP, …)              │
│                                     │ Surface                                                     │
│  ┌──────────────────────────────────▼──────────── Rust native (libburrow_host.so) ─────────────┐  │
│  │  Host compositor (wayland-server)   Presenter (ASurfaceControl/AHB)   Input translator       │  │
│  │  Audio bridge (AAudio)              Control-channel server             GPU tier helpers      │  │
│  └──────┬───────────────────────────────────────┬───────────────────────────────────────────────┘  │
│         │ Wayland (unix socket / waypipe-vsock) │ control channel (unix socket / vsock)            │
└─────────┼───────────────────────────────────────┼──────────────────────────────────────────────────┘
          │                                       │
┌─────────▼───────────────────────────────────────▼─────── Guest (proot processes OR AVF microVM) ───┐
│  kwin_wayland (nested, --xwayland)  ◄── Wayland clients: plasmashell, Konsole, Dolphin, Firefox …   │
│  Xwayland                               burrow-agent (clipboard, IME, audio, URLs, lifecycle)        │
│  dbus-daemon (session), PipeWire + WirePlumber, (systemd only under AVF)                             │
│  Debian 13 arm64 rootfs, Plasma 6, Mesa (llvmpipe / turnip+zink / venus / virgl)                     │
└──────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

**Key design decisions**
1. **KWin nests and Burrow stays tiny.** Plasma depends on KWin-specific protocols (`org_kde_plasma_shell`, window management, effects), so KWin must be the guest's compositor. The host compositor only exposes one output and one toplevel to KWin and forwards input. This keeps host code small and lets Plasma run unpatched.
2. **`ASurfaceControl` presentation.** The host hands KWin's output buffer to SurfaceFlinger as an `AHardwareBuffer` layer. The main path has no GL pass on the host, and the cursor gets its own layer.
3. **One wire format for both backends.** Only the transports differ: a Unix socket for proot, vsock (and waypipe where needed) for AVF.
4. **Rust for all native code**, host and guest, in one cargo workspace. Kotlin handles UI and Android lifecycle only.
5. **Thinness rule.** No layer, copy, thread hop or process hop is added without a measured reason. Each per-frame and per-syscall cost has a budget (§7) and a benchmark in `burrow-bench`. A performance-related PR states its before/after numbers.
6. **Fastest path per device, chosen automatically:**
   - Tab S9: proot + Turnip/Zink with KWin on the GPU, and KWin's output buffer handed to SurfaceFlinger with **zero copies**.
   - Pixel 9: an AVF VM (native syscalls), with proot + Venus as a fully supported alternative.
   - Anything else: proot + the best GPU tier the benchmark picks.

---

## 6. Component specifications

### 6.1 Android app shell (Kotlin)

- Kotlin 2.x, Jetpack Compose with Material 3, coroutines and Flow. No Java.
- Modules: `:app` (UI, activities), `:runtime` (service, runtimes, image manager, capability probe), `:native` (JNI facade and packaged `.so` files).
- **Activities**
  - `MainActivity`: onboarding wizard, home (Start / Stop / Settings), capability report, logs.
  - `DesktopActivity`: full-screen `SurfaceView` (not `TextureView`) with edge-to-edge and immersive mode. `resizeableActivity=true`. It handles `configChanges` for orientation, screen size, smallest screen size, screen layout, density, keyboard and navigation, so the Activity is never recreated on rotation or resize. It MUST support Android 16 desktop windowing and freeform resize.
- **SessionService**: a foreground service of type `specialUse`, with the `PROPERTY_SPECIAL_USE_FGS_SUBTYPE` property explaining "Runs a user-started Linux desktop session". It owns the native session and outlives `DesktopActivity`. Its notification offers *Open desktop* and *Stop session*.
- **Single process.** Compositor, runtime supervisor and UI share one process. `DesktopActivity` passes its `Surface` to native code on `surfaceCreated`/`surfaceChanged` and detaches on `surfaceDestroyed`. The session keeps running headless (see §6.13).
- **Onboarding wizard**
  1. Capability probe (§6.2.1), shown as a readable report with a *Copy JSON* button.
  2. Choose a backend (auto-selected), shell mode (Auto / Desktop / Mobile) and storage budget.
  3. Download and verify the image (§6.5), with progress, pause, resume and resume-after-kill.
  4. Optional permissions: notifications, microphone, all-files access (for `/sdcard` sharing).
  5. Optional "power user" steps, each with a copyable `adb` command:
     - granting AVF permissions (Android 16+ only). Show these with the real application ID, plus a *Re-check* button that re-runs the AVF probe:
       ```
       adb devices
       adb shell pm grant dev.burrow.desktop android.permission.MANAGE_VIRTUAL_MACHINE
       adb shell pm grant dev.burrow.desktop android.permission.USE_CUSTOM_VIRTUAL_MACHINE
       ```
     - disabling the phantom-process limit (Developer options → "Disable child process restrictions", or `adb shell settings put global settings_enable_monitor_phantom_procs false`). **Required** for the proot desktop (ADR-0013); the same card shows on Home while the limit is on.
  6. **Samsung devices only** (detected through `Build.MANUFACTURER`): a checklist with deep links into Settings:
     - battery usage set to *Unrestricted*;
     - Burrow excluded from *Sleeping apps* and *Deep sleeping apps*;
     - a note that *Auto Blocker* must stay off for sideloaded updates;
     - the DeX tips page (§6.15).
- **Settings**: scale factor; input mode default; graphics tier override; whether a hidden session freezes (and after how long); audio latency mode; `/sdcard` bind on or off; shell mode; a "Reset Plasma config" action; an "Export / import home" action (tar.zst through the Storage Access Framework).
- **Logs screen**: streams the ring-buffered logs from host native code, the runtime and the guest session (stdout/stderr of `startplasma`), each filterable, with a *Share logs* button.

### 6.2 Runtime abstraction

```kotlin
interface LinuxRuntime {
    val kind: RuntimeKind                       // PROOT, AVF
    suspend fun prepare(image: InstalledImage)  // idempotent; e.g. write resolv.conf, create disk overlay
    suspend fun start(spec: SessionSpec): RunningSession
}
interface RunningSession {
    val state: StateFlow<SessionState>          // Starting, Running, Frozen, Stopping, Exited(code, reason)
    fun waylandTransport(): Transport           // fd/socket path or vsock port
    fun controlTransport(): Transport
    suspend fun exec(argv: List<String>, env: Map<String,String> = emptyMap()): ExecResult // rescue/debug
    suspend fun freeze(); suspend fun thaw()
    suspend fun stop(graceful: Boolean = true)
}
```

`SessionSpec` holds: output size in pixels, density, refresh rate, shell (Desktop or Mobile), graphics tier, locale, timezone, DNS servers and feature flags.

#### 6.2.1 Capability probe
The probe runs at first start and on every app update. It produces a `CapabilityReport` (JSON schema in Appendix C) containing:
- Kernel page size (`sysconf(_SC_PAGESIZE)`), kernel version, SoC and GPU vendor/renderer (from a throwaway EGL context), Vulkan version and extensions, and whether `/dev/kgsl-3d0` can be opened (Adreno).
- AVF (skipped entirely when `Build.VERSION.SDK_INT < 36`):
  - `VirtualMachineManager` present;
  - capabilities (protected or non-protected VMs);
  - whether `MANAGE_VIRTUAL_MACHINE` and `USE_CUSTOM_VIRTUAL_MACHINE` are granted;
  - whether a custom Linux image can be booted: a test boot of the VM image to a vsock `Hello` within 20 s **[SPIKE-3]**.
- RAM, free storage, CPU topology (big/little core counts, from `/sys/devices/system/cpu/*/cpu_capacity` when readable).
- The **selected backend** and **graphics tier**, each with a human-readable reason.

Selection rule: use AVF if it is fully available and passed a test boot, otherwise proot. The graphics tier is the best one the backend and GPU support (§6.7).

### 6.3 proot backend

- Use the **Termux fork of proot** (`termux/proot`, git submodule), built with the NDK for `aarch64-linux-android` and its seccomp acceleration on.
- **W^X / exec restriction.** Apps targeting API 29+ cannot `execve()` files in their data directory. Therefore:
  - Ship `proot` and its loader inside the APK as `lib/arm64-v8a/libproot.so` and `libproot-loader.so`.
  - Set `useLegacyPackaging = true` (`extractNativeLibs`) so both are extracted to `nativeLibraryDir`, where execution is allowed.
  - Start the session with `ProcessBuilder(nativeLibraryDir + "/libproot.so", …)` and set `PROOT_LOADER` to the loader's path.
  - Guest ELF files are then loaded by `mmap(PROT_EXEC)` from the loader, not by `execve`.
- **Exec strategies.** The exec path is layered. The runtime probes the strategies once per device and OS build, caches the result, and uses A when it passes, else B. **[SPIKE-1]** decides which one each primary device uses. **Strategy A is the supported path; B is optional** (ADR-0006): it is kept, probed and reported, but no acceptance criterion depends on it until a device fails A. A device where both fail is reported as "exec blocked" with the probe output.
  - **Strategy A (direct, fastest):** the loader and `ld.so` `mmap(PROT_EXEC)` ELF files straight from the extracted rootfs. Executables and libraries are made read-only (`0555`/`0444`) at extraction time, which is what Android 14+ expects of dynamically loaded code.
  - **Strategy B (memfd substitution, the optional fallback; ADR-0004, ADR-0006):** proot redirects read-only `open`/`openat` of ELF files (magic check) to a **sealed `memfd` copy** of that file. This covers the program, which the loader opens, and its libraries, which `ld.so` opens, in one place. Exec permission checks (proot's `execve` pre-check, and the guest's `access`/`faccessat*` with `X_OK`) use the mode bits instead of the mount.
    - Copies are sealed (`F_SEAL_SHRINK|GROW|WRITE|SEAL`) and cached by `(dev, inode, mtime, size)` inside the proot tracer, with negative entries for non-ELF files.
    - The tracee gets the memfd by opening `/proc/<proot-pid>/fd/<n>`, so pages are shared between all guest processes (verified in SPIKE-1).
    - Side effect: `/proc/self/maps` shows `/memfd:burrow:<name> (deleted)`. This is why A stays the default wherever it works.
    - Executable mappings of anonymous shared memory are what ART's own JIT uses in the same SELinux domain. Even so, on the Tab S9 proot's loader fails under B (exit 182, cause still open); B works on desktop Linux.
    - Cost: RAM for the executable pages actually in use, compressed by zram.
    - The cache is pre-warmed for the Plasma session's core libraries in a background thread during start.
  - Both strategies are covered by `exec-probe` tests (§10.3). The capability report records the active strategy.
- **Invocation** (built by `ProotRuntime`, not hard-coded):
  ```
  libproot.so --kill-on-exit --link2symlink --sysvipc -0 \
    -r $ROOTFS -w /home/user \
    -b /dev -b /proc -b /sys \
    -b $FILES/fake-proc/stat:/proc/stat -b $FILES/fake-proc/loadavg:/proc/loadavg \
    -b $FILES/fake-proc/uptime:/proc/uptime -b $FILES/fake-proc/version:/proc/version \
    -b $FILES/fake-proc/vmstat:/proc/vmstat \
    -b $RUN:/run -b $RUN/shm:/dev/shm -b $TMP:/tmp \
    [-b /storage/emulated/0:/mnt/android]   # only if all-files access is granted
    /usr/bin/env -i <session env> /usr/lib/burrow/session-start
  ```
  - `--sysvipc` is mandatory: Android blocks the SysV IPC syscalls, and proot's extension emulates them (SPIKE-2).
  - `-0` (fake root) is used only for package management and the in-app rescue shell. The desktop session runs as the guest user `user` (uid 1000) through proot's `--change-id=1000:1000` in place of `-0`. Both map to the single Android app uid.
  - Fake `/proc` files are needed because Android hides `/proc/stat` and similar from apps. They are refreshed by the host every 2 s (the `stat` CPU counters are approximated from the host process's own usage) so system monitors don't crash.
- **Process tree and phantom processes**
  - Android 12+ may kill "phantom" child processes once there are more than 32 across all apps. Plasma needs about 25 to 40 processes.
  - On the proot backend the desktop MUST NOT start while the limit is on (`Settings.Global` `settings_enable_monitor_phantom_procs` unset or `true`). Home shows the fix-it card from §6.1 instead of enabling *Start desktop* and follows the setting live ([ADR-0013](docs/adr/0013-desktop-requires-the-phantom-process-limit-off.md); this replaces detecting the kills after the fact). AVF is not gated.
  - It MUST also keep the process count low by default: Baloo, KDE Connect, Discover notifier, kwalletd autostart and DrKonqi are disabled in the image.
- **Syscall gaps.** The Android app seccomp filter traps some syscalls with SIGSYS. proot MUST catch every one of them. See §6.3.1.
- **No systemd.** The image ships `startkderc` with `[General] systemdBoot=false`. `session-start` launches `dbus-daemon --session`, PipeWire and WirePlumber, `burrow-agent`, then `startplasma-wayland` (or `startplasmamobile`). Sessions are wrapped with `dbus-run-session`.
- **DNS.** The host writes `/etc/resolv.conf` from `ConnectivityManager.getLinkProperties(activeNetwork).dnsServers` at session start and on every `NetworkCallback` change. `/etc/hosts` is static.
- **Networking** otherwise "just works": guest sockets are app sockets and need the `INTERNET` permission.

#### 6.3.1 Catching seccomp-blocked syscalls (SIGSYS)

Zygote installs a seccomp filter in every app process, and guest processes inherit it. Syscalls outside Android's app allowlist get `SECCOMP_RET_TRAP`, which delivers **SIGSYS** and by default kills the process.

When filters stack, the highest-precedence action wins, and TRAP beats proot's own `SECCOMP_RET_TRACE`. So proot cannot rely on its seccomp acceleration to see these syscalls. It MUST handle them at the **signal-delivery-stop**, before the guest ever sees the signal.

**Mechanism.** Termux's proot already implements steps 1–3 and 5 (`src/tracee/seccomp.c`), and Burrow reuses it (ADR-0004). Burrow's patches in `patches/proot/` add step 4 and the signal fix below (0003):
1. On a ptrace signal-delivery-stop for `SIGSYS`, call `PTRACE_GETSIGINFO`. If `si_code != SYS_SECCOMP`, pass the signal through unchanged. Also pass it through if `si_errno` (the filter's `SECCOMP_RET_DATA`) is nonzero: Android's filter traps with data 0, so the trap comes from a filter the guest installed itself, such as Firefox's content sandbox, whose own SIGSYS handler expects it (`patches/proot/0007`, ADR-0012). Android traps that arrive while the guest blocks SIGSYS (glibc's new threads call `set_robust_list`) make the kernel reset the guest's SIGSYS handler; proot records the guest's `rt_sigaction(SIGSYS)` and re-installs the handler before delivering the guest's next trap (`patches/proot/0008`).
2. Read `si_syscall`, `si_arch` and `si_call_addr`. Look up the syscall number in the **policy table** (below).
3. Apply the policy. Write the result into the return register (`x0`) through `PTRACE_SETREGSET`/`NT_PRSTATUS`, so execution resumes *after* the `svc` instruction. Resume the tracee with signal 0, which **suppresses SIGSYS**.
4. Log the first occurrence of each `(syscall, executable)` pair to the session log as `sigsys: <name>(<nr>) in <exe> → <policy>`. Logging is always on in debug builds, and on in release builds when `BURROW_SIGSYS_LOG=1`.
5. Unknown syscalls (not in the table) default to **`-ENOSYS`**. Never kill the process, never pass a SIGSYS of Android's filter through.

The handler MUST work whether or not proot's seccomp acceleration is active, and on every thread (`PTRACE_O_TRACECLONE` is already set by proot).

**Signals during emulation (MUST, M1).** proot emulates some trapped syscalls by rewriting them into allowed replacements (`accept` → `accept4`, `select` → `pselect6`, `poll` → `ppoll`, …) and restarting the tracee on them. A signal MUST interrupt a blocking replacement exactly as it would the original:
- **During the replacement:** upstream already handles this. The replacement exits with `-ERESTART*` before the signal-delivery-stop, the original registers are restored, and the kernel then returns `EINTR` or restarts the original (trapped) syscall, which is emulated again.
- **Between the rewrite and the replacement's entry:** upstream held the signal back until the replacement returned, so a blocking `accept4`/`pselect6` ignored it. Burrow's patch `patches/proot/0003` cancels the rewrite instead and delivers the signal; the guest re-issues its syscall after the handler (SPIKE-2).
- **Inherited signal state (MUST, M1):** an Android app process (ART) blocks `SIGPIPE`, `SIGQUIT` and `SIGUSR1` in every thread, and a child started from it inherits that mask across `execve`. proot therefore starts the guest from a clean signal state: no blocked signal and no ignored one (`patches/proot/0004`, enabled by `PROOT_BURROW_RESET_SIGNALS=1`, which `burrow-runtime` always sets). Without it, guest `SIGUSR1` handlers never run and writes to a closed pipe return `EPIPE` instead of ending the writer (found on the Tab S9).
- `sigsys-probe` checks `EINTR`, `SA_RESTART`, a 200-run signal race and that it starts with no blocked signal. `ci/sigsys-sim.sh` and `ci/arm64-vm.sh` start proot under the ART signal mask and fail on any held-back signal.

**Policy table** (`ci/sigsys-policy.tsv`, reviewed by hand and checked by `ci/gen-sigsys-policy.py check`; the behavior itself lives in proot's handler and extensions):
- **Source of truth for "what can trap":** bionic's `SYSCALLS.TXT`, `SECCOMP_ALLOWLIST_{APP,COMMON}.TXT` and `SECCOMP_BLOCKLIST_{APP,COMMON}.TXT`, vendored in `third_party/bionic-seccomp/` for every API level from 35 up to `main`. CI fails when a new Android release adds a blocked syscall that has no policy entry, or when an `EXT:` entry names an extension that does not handle it.
- **M0 result:** arm64 blocks 110 syscalls on API 35 (106 on 36, 109 on main). 8 are emulated by proot core, 6 by `fake_id0`, 12 by `sysvipc`, and 83 answer `-ENOSYS`. `clone3` is **allowed** by Android.
- **Policies:**
  - `ENOSYS`: the default; glibc and most libraries then fall back. Examples from the M0 table: `io_uring_*`, `landlock_*`, `memfd_secret`, `rseq` (also disabled through `GLIBC_TUNABLES`, Appendix D), `kcmp` (check Mesa in M5).
  - `EPERM`: for privileged operations where the caller expects a permission error. Candidates: `mount`, `umount2`, `pivot_root`, `setns`, `unshare` (user/mount namespaces), `keyctl`, `add_key`, `request_key`.
  - `EMULATE(fn)`: re-implement with allowed syscalls, through proot's syscall-replacement machinery. Candidates: `faccessat2` → `faccessat` (+ flags handled in proot), and any others SPIKE-2 finds on hot paths.
  - `FAKE_OK`: return 0 for harmless no-ops (e.g. some `sched_setattr`/`ioprio_set` calls). This MUST be justified in a comment per entry.
- The candidate lists above are starting points. The generated table plus SPIKE-2's on-device log decide the real entries.

**Consequences to document for users:** Flatpak, bubblewrap, Snap, Docker/Podman and anything else needing namespaces or `mount` will not work under proot, because those syscalls are blocked. They do work under AVF.

**Tests:**
- `sigsys-probe`, a guest test binary in the test rootfs, calls every syscall in the blocklist for the device's API level. It asserts that each call returns the policy's errno or emulated result, and that the process survives. It runs in the instrumented test (§10.3) and prints a table.
- A unit test of the generator checks the table covers every syscall in the bionic lists.
- The devhost CI cannot reproduce Android's filter directly. `ci/sigsys-sim.sh` installs an equivalent seccomp TRAP filter, built from the same bionic lists, in a wrapper process on x86_64/aarch64 Linux and runs `sigsys-probe` under proot there. The handler logic is therefore tested in CI too.

#### 6.3.2 Keeping the translation layer thin

Under proot, CPU code runs natively. The overhead comes from syscalls that need path translation (`openat`, `newfstatat`, `statx`, `faccessat`, `readlinkat`, `execve`, …). Each one costs ptrace stops and context switches. Plasma's cold start makes tens of thousands of them: fontconfig, icon themes, KSycoca, QML imports. Burrow attacks this in three layers, measured with `burrow-bench`.

1. **Fewer syscalls** (in the image, M3):
   - Pre-build every cache at image build time: `fc-cache`, `kbuildsycoca6`, `gtk-update-icon-cache` and the Qt QML disk cache (pre-generated `.qmlc`).
   - Run `ldconfig` and `update-mime-database`.
   - Set `QT_QPA_PLATFORMTHEME`, `XDG_*` and `QML_IMPORT_PATH` explicitly so libraries don't probe paths.
   - Disable autostarted services nobody needs (§6.3).
2. **Cheaper syscalls under proot (T0, M7):**
   - Use proot's seccomp mode, so only path syscalls trap (`SECCOMP_RET_TRACE`) and everything else runs at full speed.
   - Add a **canonicalization cache** in proot. Resolving each guest path component currently costs an `lstat` in the tracer. Cache the results, and invalidate on every rename, unlink, symlink, mkdir, rmdir, mount-bind or chdir the tracer sees. All guest filesystem changes pass through proot, so the cache stays coherent. Host-side writers (extractor, "send to Linux") call an invalidate hook.
   - Use `process_vm_readv` and `process_vm_writev` for argument access instead of `PTRACE_PEEKDATA` word loops.
   - **CPU co-location of tracer and tracees.** In SPIKE-10, cross-CPU wake-ups dominated the cost: pinning proot and its tracee to one CPU cut translated `stat` p50 from 33.5 µs to 8.9 µs on desktop. M7 MUST measure an affinity policy on both devices, for example keeping proot and the session on one CPU cluster, or one tracer thread per CPU. Pinning the whole desktop to a single CPU is not acceptable.
3. **Fast path T1: seccomp user notification instead of ptrace** (`SECCOMP_RET_USER_NOTIF`, M7, gated by **[SPIKE-10]**):
   - The guest's filter returns `USER_NOTIF` for hot read-only path syscalls (`openat`, `newfstatat`, `statx`, `faccessat`/`faccessat2`, `readlinkat`, `getdents64` on translated fds, `chdir`). A supervisor thread performs them on the guest's behalf with the translated path:
     - fds are installed with `SECCOMP_IOCTL_NOTIF_ADDFD` + `SECCOMP_ADDFD_FLAG_SEND`;
     - struct results are written with `process_vm_writev`;
     - relative `dirfd`s are resolved through `pidfd_getfd`.
     
     That is one round trip instead of several ptrace stops with register get/set.
   - Set `SECCOMP_USER_NOTIF_FD_SYNC_WAKE_UP` (Linux ≥ 6.6) where the kernel has it. In SPIKE-10 it was the difference between 1.8× and 5.6× over T0. Without it, T1's gain rests on the co-location policy above.
   - `execve`, mutating path syscalls and rare cases stay on the ptrace path (`SECCOMP_RET_TRACE`). Precedence works out: Android's filter returns ALLOW for these syscalls, and USER_NOTIF and TRACE both rank above ALLOW.
   - In T1, the SIGSYS catch-all (§6.3.1) MAY move from the tracer into a SIGSYS handler that the loader installs in each guest process (sets `x0` in the `ucontext` and returns), with no ptrace stop. A guest program that installs its own SIGSYS handler falls back to the tracer path.
   - T1 is only enabled when its benchmark gates pass (§7). T0 remains the always-available baseline.

`burrow-bench` (a guest binary plus a host harness) reports `stat`/`open`/`readlink` latency (p50/p99), `exec` latency, and Plasma cold start split into phases (proot start → KWin first frame → plasmashell ready). It runs on both primary devices for every change to proot, the loader or the image.

### 6.4 AVF backend **[SPIKE-3, SPIKE-4]**

- Use `android.system.virtualmachine` (`VirtualMachineManager`, `VirtualMachineConfig`, `VirtualMachine`) to boot a **non-protected** VM with a custom Linux kernel, initrd and disk images. This is the same mechanism the AOSP "Linux Terminal" app uses.
  - **Requirements (confirmed by prior art from the product owner):**
    - Android 16 or later;
    - an arm64 device that supports custom AVF VMs;
    - `MANAGE_VIRTUAL_MACHINE` and `USE_CUSTOM_VIRTUAL_MACHINE` granted once with `adb shell pm grant`. These permissions are not grantable at runtime, so the onboarding flow in §6.1 shows the commands.
  - SPIKE-3 still has to confirm on a device which API surface we use for the custom-image configuration (public vs. `@SystemApi`/hidden builder methods, and any hidden-API exemption needed). Record the exact calls in the spike report.
  - **If the spike fails on a given device or build, AVF stays an "experimental" backend that is only enabled when the probe succeeds. proot remains the default, and no other milestone is blocked.**
- **Guest image**
  - `vmlinux`: Debian arm64 kernel, or a custom minimal config with virtio-blk/-vsock/-gpu/-fs/-net and `CONFIG_DRM_VIRTIO_GPU`.
  - `initrd`.
  - `rootfs.img`: an EROFS read-only base plus an ext4 sparse overlay disk for `/home` and changes (overlayfs in the initramfs). This lets the base image be replaced atomically on update.
  - systemd runs normally. The session runs as `user`, auto-logged-in through a systemd user service, so no display manager is needed.
- **Resources.** vCPUs = number of big and mid cores. RAM = min(50% of device RAM, 6 GB), with memory balloon enabled if available.
- **Transports**
  - Control channel: vsock port 5000 (`VirtualMachine.connectVsock`).
  - **Display, preferred:** virtio-gpu with a cross-domain/Wayland context, if AVF exposes GPU or display devices to custom VMs. KWin then gets a real DRM render node and runs its OpenGL backend. **[SPIKE-4]**
  - **Display, fallback:** **waypipe** (Rust, v0.10+) over vsock. `waypipe server` runs in the guest and `waypipe client` is cross-compiled into the host `.so` and connected to the host compositor. Use `--compress lz4` and damage-only transfers. KWin uses Tier S (llvmpipe, surfaceless + readback, ADR-0005) inside the VM in this mode.
  - Audio: through the agent (§6.10).
- **Networking.** Custom VMs may have no NIC. The default is a **user-mode network over vsock**: a guest `tap0` is bridged to a vsock stream, and the host runs `libslirp` (BSD-3) built with the NDK, so outbound connections become ordinary app sockets. DNS is handled by slirp.
- **File sharing.** Use virtiofs if available. Otherwise use the agent's SFTP-over-vsock bridge for `/mnt/android` (optional, after v1).

### 6.5 Guest image (rootfs)

- **Base:** Debian **testing** arm64 from a pinned `snapshot.debian.org` timestamp (ADR-0003, accepted), built reproducibly with `mmdebstrap` in CI (`rootfs/build.sh --snapshot <timestamp>`). Nested KWin handles a fractional host scale only from **6.7** on (SPIKE-6).
  - The full profile takes **Plasma 6.8** from the same snapshot's experimental suite, pinned by `rootfs/apt/pin-plasma-6.8.sh`, with **Burrow's KWin** (`rootfs/debian/build-kwin-deb.sh`: Debian's `kwin` source + `patches/kwin`, ADR-0005) (ADR-0010). Stock KWin 6.7.4 crashes in apps on Android (no uevent netlink socket under SELinux).
  - The snapshot pin only moves after the devhost test and an on-device smoke test pass. A stable channel returns with Debian 14.
- **Package set** (minimal, `--no-install-recommends`; the final list lives in `rootfs/packages.txt`):
  - `kwin-wayland`, `plasma-workspace`, `plasma-desktop`, `plasma-mobile`, `xwayland`, `konsole`, `dolphin`, `kate`, `systemsettings`, `breeze`, `pipewire`, `pipewire-pulse`, `wireplumber`, `dbus`, `dbus-user-session`, `fonts-noto-core`, `fonts-noto-color-emoji`, `locales`, `ca-certificates`, `sudo`, `apt`, `xdg-utils`;
  - explicitly **excluded**: `plasma-nm`, NetworkManager, `polkitd` agents, `plasma-discover`, `baloo` indexer, `kdeconnect`, `drkonqi`;
  - the **burrow-guest** `.deb` (agent, IME bridge, session scripts, defaults);
  - optional meta-packages offered in-app: `burrow-apps-internet` (Firefox ESR), `burrow-apps-office` (LibreOffice), `burrow-apps-dev`.
- **Mesa:** Burrow's own build of Mesa, pinned over Debian's. Since M5 ([ADR-0014](docs/adr/0014-gpu-on-adreno-before-input-ux.md)) this is Debian's own `mesa` source at the snapshot (26.2.8) with one change, `-Dfreedreno-kmds=msm,kgsl` (Debian builds msm only), as `+burrow1` `.debs` (`rootfs/debian/build-mesa-deb.sh`) installed into the arm64 full image. Debian's driver set already has zink, llvmpipe, virgl, freedreno (Turnip), lavapipe and venus.

  This gives Turnip over KGSL for Adreno, Venus for non-Adreno and AVF, and lavapipe/llvmpipe as the fallback. Shipping it from Burrow's own apt repository (for updates inside the guest) is still to do.
- **Defaults baked in** (`/etc/xdg` overrides):
  - Breeze theme, animations shortened by half, no desktop effects that need blur in Tier S, single-click open, touch-friendly scrollbar width on Mobile.
  - Baloo off; KWallet disabled (PAM auto-unlock is impossible); DrKonqi off; the "discover notifier" autostart removed.
  - `kwinrc`: `[Compositing] LatencyPolicy=Low`; `[Wayland] InputMethod=/usr/lib/burrow/burrow-ime.desktop`.
- **Artifacts per release**
  1. `rootfs-<ver>-arm64.tar.zst`, used by proot. Extracted by the host with Rust `tar` + `zstd`, keeping symlinks, modes and `--link2symlink`-compatible hard links.
  2. `vm-<ver>-arm64.{vmlinux,initrd,erofs}`, used by AVF.
  3. `manifest.json` with version, sizes, SHA-256 hashes and minimum app version, signed with **minisign** (Ed25519). The public key is compiled into the app.
- **Profiles:** `rootfs/build.sh --profile base` (`rootfs/packages-base.txt`: apt, sudo, dbus, locales, no desktop; M1) and `--profile full` (adds `rootfs/packages.txt`; M3). Both create `user` (uid 1000, passwordless sudo), point `sources.list` at the pinned snapshot, keep translations (the session follows the Android locale) and drop docs except `copyright` files. Builds run `mmdebstrap` in a Debian testing container (`rootfs/Dockerfile.builder`).
- **Download:** HTTPS from GitHub Releases, with HTTP range resume and a WorkManager long-running worker (foreground). Images live in one rolling pre-release tagged `images` (so they never become the app's "latest" release): each tarball keeps its versioned name, and `manifest.json` + `manifest.json.minisig` are replaced last, so a published manifest never names a missing file. Verify hashes and signature **before** extracting. Extract into `filesDir/images/<ver>/` and switch the `current` symlink atomically. Files keep their permission bits, and setuid/setgid where the filesystem allows them. Android drops those on app data, so the installer also writes the image's setuid/setgid files to `setid.list` beside the rootfs. proot (`PROOT_BURROW_SETID_LIST`, patches/proot/0006) makes an exec of a listed file pretend root, which is how `sudo` works in the guest (ADR-0011). Directories keep the sticky bit.
- **Updates:**
  - `apt` works inside the guest, which covers most updates.
  - Image-level updates replace the base (AVF: swap the EROFS image; proot: offer "reinstall base, keep /home").
  - `/home/user` lives at `filesDir/home` outside the rootfs (proot binds it), so a base reinstall never touches user data.

### 6.6 Host compositor

**Language and stack:** Rust, using the `wayland-server` crate (wayland-rs) and the Smithay protocol helpers where they fit (seat, xdg-shell, data device, shm). Presentation is custom (Android); Smithay's DRM, libinput and udev backends are not used.

**Scope:** a *minimal* compositor designed for exactly one primary client (KWin), plus `waypipe client` in AVF mode, which acts as a proxy for KWin anyway. It MUST still behave correctly with any well-behaved client, so it can be tested with `foot` and `weston-simple-*` (§10).

- **Globals and protocols:** see Appendix A for the checklist and versions.
- **Window model:** a single output sized to the `Surface` (physical pixels) and a single **fullscreen** `xdg_toplevel`. The compositor sends configures matching the surface size, in **logical** units (physical / scale), which makes KWin's nested output follow resize and rotation (SPIKE-6: GO). Further toplevels (unexpected) are stacked on top; popups and subsurfaces are supported.
- **Scale:** advertise `wl_output.scale = 1` and `wp_fractional_scale_v1` with the user-selected factor (default from Android density: `densityDpi/160`, rounded to a 1/120 step), plus `wp_viewporter`.
  - **KWin ≥ 6.7** renders at physical size = logical × scale on its own (SPIKE-6). Its buffer can be up to 1 px smaller than the surface because of rounding. The host presents it 1:1, without resampling, and leaves the remainder transparent.
  - **KWin < 6.7** ignores fractional scale, and forcing one from inside the guest (`kscreen-doctor`) is lost on resize or crashes KWin. For such images the host MUST round the scale to the nearest integer ≥ 1 and advertise it as `wl_output.scale`.
- **Buffers**
  - `wl_shm`: memfd-backed pools, mapped once. On commit, copy only the **damaged rectangles** into a triple-buffered AHB swapchain (usage `CPU_WRITE_OFTEN | GPU_SAMPLED_IMAGE | COMPOSER_OVERLAY`) using `AHardwareBuffer_lock` and NEON memcpy, then present.
    - Formats: `ARGB8888` and `XRGB8888`, matching `AHARDWAREBUFFER_FORMAT_R8G8B8A8_UNORM` / `R8G8B8X8` with a swizzle.
    - If the swizzle is needed, use a cheap NEON BGRA→RGBA pass or ask clients for ABGR8888 first; the KWin readback path (ADR-0005) writes either without a swizzle, and we prefer `ABGR8888` to avoid swizzling.
  - `zwp_linux_dmabuf_v1` (v4 with feedback): **only** in Tiers G1 and G2 (§6.7).
- **Subsurfaces = overlay layers (ADR-0005 Stage A.2).** KWin's nested backend puts each output layer on a `wl_subsurface` of its toplevel: the primary layer, the cursor, and, with the Burrow patch, **client wl_shm buffers of fast-updating windows** (≥ 20 fps, or fullscreen and opaque).
  - The host MUST map each such subsurface to its **own child `ASurfaceControl`** with its own damage-copy AHB swapchain, position, crop (`wp_viewporter` source) and z-order. Each subsurface is copied only where it is damaged and composited by the **hardware composer**, never by a host GPU pass.
  - Subsurfaces are created, moved and destroyed as windows start and stop updating, so this MUST be cheap: no reallocation while the buffer size is unchanged.
  - Damage arrives in buffer coordinates and MUST be honoured per subsurface. KWin sends exact client damage while the same window stays on a layer.
- **Presenter (`ASurfaceControl`)**
  - Create a child `ASurfaceControl` from the `SurfaceView`'s `ANativeWindow` (`ASurfaceControl_createFromWindow`). Layers: `content` (KWin output), one per overlay subsurface (see above), and `cursor` (when a hardware or relative pointer is active).
  - Each frame sends one `ASurfaceTransaction` with `setBuffer` (acquire fence), `setDamageRegion`, `setBufferTransform` (rotation), `setFrameTimeline` (vsync id from `AChoreographer_postVsyncCallback`), and `setFrameRate` matching the client's cadence (60, 90 or 120 Hz, with `ANATIVEWINDOW_CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS`).
  - `setOnComplete` and `setOnCommit` drive `wl_buffer.release`, `wp_presentation_feedback.presented` (with real present timestamps) and `wl_surface.frame` callbacks.
  - `ASurfaceControl` is the only presenter: every supported release has it (ADR-0007, no GLES fallback).
- **Frame pacing**
  - Frame callbacks are throttled to Choreographer vsync. While the Activity is hidden, **no frame callbacks are sent** (KWin and its clients idle), except one every 1 s if "keep animating in background" is on.
  - The compositor thread uses ADPF: create an `APerformanceHint` session for the compositor and copy threads, with a target duration equal to the vsync period, and report actual work through `APerformanceHint_reportActualWorkDuration2`. Use `AThermal_getThermalHeadroom` to step down to 60 Hz under thermal pressure.
- **Threading:** one compositor event-loop thread (Wayland dispatch, protocol state, damage copies and transactions; a separate presenter thread only when measured necessary, ADR-0008); input arrives from JNI into a lock-free SPSC ring that the compositor thread drains.
- **Memory:** at most 3 output-sized AHBs in Tier S, plus at most 3 AHBs per active overlay subsurface, sized to its buffer. Pools are unmapped on client disconnect. The host process (excluding guest) SHOULD use < 120 MB at 2560×1600.

### 6.7 Graphics tiers

| Tier | KWin compositing | Client rendering | Host import | Applies to |
|---|---|---|---|---|
| **S: Software** (baseline, MUST work everywhere) | KWin OpenGL on llvmpipe, surfaceless EGL, damage-only readback to wl_shm; fast-updating windows bypass it on shm overlay layers (Burrow KWin patch, ADR-0005) | llvmpipe GL / lavapipe Vulkan (`LP_NUM_THREADS` = big+mid cores); Qt Quick backend chosen per benchmark (`software` vs llvmpipe GL) | shm damage-copy into one AHB per layer, composited by HWC | proot on all GPUs; AVF without virtio-gpu |
| **G1: Accelerated compositing** | KWin OpenGL on Zink (Turnip on Adreno; Venus elsewhere), surfaceless EGL, damage-only readback to wl_shm (ADR-0005 Stage A) | **Adreno:** Turnip (KGSL) + Zink. **Others:** Venus over `vtest` to a host-side `virglrenderer` running on Android Vulkan. Frames are read back into shm. | shm | proot, when it measurably beats S **[SPIKE-7]** |
| **G2: Zero-copy GPU** | KWin OpenGL (EGL on Zink/Turnip, or on virtio-gpu in AVF) | GPU, with dmabuf between clients and KWin | **AHB-backed dmabufs** imported zero-copy, or virtio-gpu blob resources | AVF with virtio-gpu; proot + Adreno only via a patched KWin path **[SPIKE-8]** |

Notes:
- **KWin needs a patch under proot (ADR-0005).** KWin's nested `wayland` backend only enables OpenGL when the host advertises `linux-dmabuf` and KWin has a DRM render device or `/dev/udmabuf`. Android apps have neither. KWin ≤ 6.7 then fell back to QPainter, but **KWin 6.8 removed QPainter compositing** and quits instead (bake-off, [report](docs/spikes/BAKEOFF-base-image.md)). Burrow therefore carries a KWin patch (`patches/kwin/`, `BURROW_KWIN_SURFACELESS=1`):
  - **Stage A (Tiers S and G1):** a `RenderDevice` on `EGL_PLATFORM_SURFACELESS_MESA`, so the Mesa driver is chosen by env. KWin renders each layer into one persistent texture (buffer age 1), and each wl_shm buffer receives a `glReadPixels` of only the region it missed. The cursor is a separate layer.
  - **Stage A.2 (Tiers S and G1, on by default):** windows that update fast (KWin's own rule: ≥ 20 fps, or fullscreen and opaque) skip KWin's compositor. Their client wl_shm buffer goes straight onto a host subsurface (§6.6), with the client's damage. While a window is on a layer it has square corners. Opt out with `BURROW_KWIN_SHM_OVERLAYS=0`.
  - **Stage B (G2, M5):** the layer buffers become host-allocated AHBs passed over `burrow_hwbuffer_v1` and imported as EGLImages on Zink/Turnip. The host presents them directly. This removes the readback.
- **Per-device priorities:**
  - **Galaxy Tab S9 (Adreno 740):** G2 is the target and the default once it works (M5). Turnip supports a7xx with the KGSL kernel interface, which apps may open.
    - **G1 first** (ADR-0014): the app asks for G1 when the probe finds an Adreno and can open `/dev/kgsl-3d0` (`BURROW_GPU_TIER=G1`; Home → Graphics: Automatic, GPU, Software). `session-start` uses G1 only if Burrow's Mesa is installed, KGSL opens and `eglinfo` shows Zink on Turnip; that check is cached per driver build. Otherwise it falls back to S and logs why. G1 sets `GALLIUM_DRIVER=zink` (KWin and GL apps) and `MESA_VK_WSI_DEBUG=sw` (Vulkan swapchains present through wl_shm, as the host offers no dmabuf before G2). Plasma's QtQuick stays on its software backend until measured (SPIKE-7).
    - Start with **linear** AHBs for KWin's output (simplest import, no gralloc metadata).
    - Then move to **UBWC-compressed** buffers if the benchmark shows a bandwidth win (this needs Qualcomm gralloc layout metadata; part of SPIKE-8).
    - KWin's output AHB is passed to `ASurfaceTransaction_setBuffer` directly. No host copy and no host GPU pass.
  - **Pixel 9 (Mali-G715):**
    - Under AVF, use virtio-gpu if SPIKE-4 is GO, otherwise Tier S inside the VM.
    - Under proot, use Venus over vtest to a host-side `virglrenderer` on the Mali Vulkan driver (G1, M9). The G2 variant has the host allocate the render targets as AHBs and present them directly (SPIKE-12).
- Pick the tier automatically from the probe plus a **30-second microbenchmark** on first run (Konsole scroll + Dolphin resize + a KWin overview open/close, scripted through the agent), and cache the result. Users can override it.
- Default env for each tier lives in `/usr/lib/burrow/tiers/<tier>.env` in the image and is set by the agent before `startplasma`.

### 6.8 Input

The host translates Android input into Wayland events on its `wl_seat`. KWin then forwards them to Plasma.

- **Keyboard (hardware)**
  - Use `KeyEvent.getScanCode()`, which is the Linux evdev code for physical keyboards, so `keycode = scanCode + 8` for XKB.
  - The host sends an XKB keymap generated from Android's active `KeyboardLayout`: map the Android layout name to XKB layout/variant through a table, defaulting to `us`.
  - Nested KWin ignores the host keymap and applies its own to the key codes. At session start the host therefore passes the attached keyboard's layout (`BURROW_XKB_LAYOUT`/`_VARIANT`), and `session-start` writes it to Plasma's `kxkbrc` when it changed. A keyboard attached later, or a layout change, applies at the next session start.
  - Handle modifiers, key repeat (`wl_keyboard.repeat_info` from system settings) and `Meta`/`Super`.
  - Request system-shortcut capture where the platform allows it, so `Alt+Tab` and `Meta` go to Plasma when the desktop is focused and full-screen. **[SPIKE-9]** finds the exact API for the target levels and its permission or role requirements.
- **Soft keyboard / IME**
  - Composed and committed text from any Android IME reaches Linux apps through **`burrow-ime`**, a guest process that KWin launches as its input method (`zwp_input_method_v1`).
  - Flow: a Linux text field focuses → KWin activates the IM → `burrow-ime` tells the host over the control channel → the host shows the Android IME through a hidden `EditText`-style `InputConnection` → `commitText` and `setComposingText` go back as preedit and commit strings.
  - Keys an IME sends as key events (Enter, Backspace, arrows) go through the keyboard path using a keyCode→evdev table (Appendix B).
  - A floating toolbar button toggles the IME manually. It is also reachable with a three-finger tap.
- **Touch** (selected in the overlay menu; the default is per shell):
  - **Direct touch:** `wl_touch` passthrough (multi-touch, with Android pointer IDs mapped to Wayland touch IDs). Default for Plasma Mobile.
  - **Touchpad mode:** relative pointer, one-finger move, tap = left click, two-finger tap = right click, two-finger scroll (`wl_pointer.axis` + `axis_source=finger` + `axis_value120`), tap-and-hold-drag, pinch = zoom (Ctrl+scroll). Default for Plasma Desktop on phones.
  - **Tablet:** direct pointer at the touch position (mouse emulation) with long-press = right click. Default for Desktop on tablets.
- **Stylus:** `zwp_tablet_v2` (pressure, tilt, eraser, hover from `TOOL_TYPE_STYLUS`/`ERASER`), which falls back to pointer emulation if KWin does not bind it.
- **Mouse and physical touchpad**
  - Absolute pointer normally.
  - When a client requests `zwp_pointer_constraints_v1` lock (games, 3D apps), call `View.requestPointerCapture()` and feed `zwp_relative_pointer_v1` deltas from `onCapturedPointerEvent`.
  - Scroll uses `AXIS_VSCROLL`/`AXIS_HSCROLL`, high-resolution where provided.
  - Physical touchpad gestures (Android 14+ `CLASSIFICATION_TWO_FINGER_SWIPE` / `MULTI_FINGER_SWIPE`) map to pointer gestures (`zwp_pointer_gestures_v1`), which KWin uses for overview and virtual desktops.
  - **Cursor (lowest latency):** convert the client's `wl_pointer.set_cursor` surface into an Android `PointerIcon` (`PointerIcon.create(bitmap, hotX, hotY)`, cached by content hash) and set it on the view. The system input pipeline then draws and moves the pointer on its own sprite layer, without waiting for a guest frame.
  - Animated cursors and cursors larger than the platform limit fall back to the `cursor` SurfaceControl layer with `PointerIcon.TYPE_NULL`.
- **Gamepad:** out of scope for v1 (future: uinput-like forwarding through the agent).
- **Overlay UI** (Compose, drawn over the `SurfaceView` and hidden by default): an edge swipe from the right opens a drawer with IME toggle, input mode, scale, screenshot, freeze/stop, and "send Ctrl+Alt+… combos".

### 6.9 Guest agent and control protocol

- **`burrow-agent`** (Rust, static-PIE where possible, in the `burrow-guest` `.deb`) starts before `startplasma` and runs for the whole session.
- **Transport:** a stream socket. proot uses a Unix socket at `$XDG_RUNTIME_DIR/burrow/control.sock`, created by the host before launch and passed by path through env `BURROW_CONTROL`. AVF uses vsock port 5000.
- **Framing:** a u32 little-endian length prefix, then a `postcard`-serialized message using shared types from the `burrow-proto` crate, which both host and guest depend on. Every message carries `{id: u64, kind: Request|Response|Event}`. Protocol version negotiation (`Hello{proto_version, agent_version, capabilities}`) happens first. On a major-version mismatch the host refuses and shows "update image".
- **Messages (v1)**
  - Lifecycle: `Hello`, `Ping`, `SessionReady` (sent when `plasmashell` registers on D-Bus), `PrepareFreeze`, `Thawed`, `RequestStop` (runs `qdbus org.kde.Shutdown /Shutdown logout`), `SessionExited`.
  - Display: `OutputInfo{w,h,scale,refresh}`, sent host→guest. The agent applies it with `kscreen-doctor` when a mode change is needed beyond what the nested configure handles.
  - Clipboard: `ClipboardOffer{mime_types}`, `ClipboardRequest{mime}`, `ClipboardData{mime, bytes}`, in both directions. The guest side uses `ext_data_control_v1` (or `zwlr_data_control_v1`) on KWin. The host side uses `ClipboardManager`. v1 syncs text plus `image/png`.
  - IME: `ImeActivate{surrounding_text, cursor, content_type}`, `ImeDeactivate`, `ImePreedit`, `ImeCommit`, `ImeDeleteSurrounding`, `ImeKeysym`.
  - Open URL: `OpenUri{uri}`. In the guest, `xdg-open` for `http(s)`, `mailto` and `geo` is handled by a `burrow-open` `.desktop` handler; the host fires `Intent.ACTION_VIEW`.
  - Notifications (optional, M10): mirror Plasma notifications to Android notifications when the desktop is hidden.
  - Audio: stream setup (§6.10).
  - Battery and power (optional): the host pushes `BatteryState`, and the agent exposes a minimal `org.freedesktop.UPower` D-Bus service so the Plasma battery applet works.
  - Exec (debug): run a command and stream stdout/stderr, used by the rescue shell on the Logs screen.

### 6.10 Audio

- **Guest:** PipeWire, WirePlumber and `pipewire-pulse` (so PulseAudio and ALSA apps work through the plugins). The image installs a PipeWire config fragment that creates:
  - a **sink**: `module-pipe-tunnel` (`tunnel.mode=sink`) writing S16LE stereo at 48 kHz to `$XDG_RUNTIME_DIR/burrow/audio-out.fifo`;
  - a **source**: `module-pipe-tunnel` (`tunnel.mode=source`) reading `audio-in.fifo`, created only if the host reports microphone permission.
- The **agent** relays the FIFOs to the host over a dedicated stream: a second Unix socket (proot) or vsock port 5001 (AVF). In proot the host MAY instead open the FIFOs directly, with no agent hop; use direct mode there.
- **Host:** AAudio (through the Rust `ndk` crate or a thin C shim) in `PERFORMANCE_MODE_LOW_LATENCY`, shared mode, 48 kHz. It uses a jitter buffer of 2 bursts (low-latency mode) or 20 ms (power-saving mode). Input uses an AAudio input stream after the user grants `RECORD_AUDIO`.
- **Targets:** output latency ≤ 50 ms (low-latency mode). No underruns during a 10-minute music-playback test while scrolling in Dolphin.
- Audio focus: request `AUDIOFOCUS_GAIN` on the first non-silent output, and duck or pause when other apps take focus.

### 6.11 Files, storage and sharing
- The guest `/home/user` maps to `filesDir/home` (proot) or the overlay disk (AVF).
- Optionally, `/mnt/android` maps to `/storage/emulated/0` when `MANAGE_EXTERNAL_STORAGE` is granted (proot) or through virtiofs (AVF, if available).
- "Send to Linux": Burrow registers for `ACTION_SEND` and `ACTION_VIEW` on any mime type and copies the content (through `ContentResolver`) into `~/Downloads/Android/`. The agent then shows a Plasma notification.
- "Share from Linux": a Dolphin service-menu entry, "Share to Android", sends `ShareFile{path}`. The host exposes the file through a `FileProvider` and fires the share sheet.

### 6.12 Display integration and convergence
- **Resize and rotation:** `surfaceChanged(w,h)` → compositor output mode change plus `xdg_toplevel.configure` → KWin resizes its nested output → Plasma relayouts. The target is a relayout visible within 300 ms of the rotation finishing.
- **Insets:** with edge-to-edge, display-cutout and system-bar insets are passed as an exclusion. The default is to draw full-bleed and let Plasma's panel avoid the cutout via a guest-side KWin output "reserved area" set by the agent. Fallback: letterbox the content.
- **Shell selection (at session start):**
  - `Mobile` if the smallest width is < 600 dp and the main display is the built-in panel.
  - `Desktop` otherwise: tablets, unfolded foldables, external displays and Android desktop windowing.
  - Changing shell requires a session restart (v1), which the overlay offers.
- **External display:**
  - When `DisplayManager` reports an external display (USB-C DP / HDMI), the app offers "Move desktop to external display".
  - It relaunches `DesktopActivity` with `ActivityOptions.setLaunchDisplayId` and restarts with the Desktop shell if needed. The phone screen can then become a **touchpad** (a `TouchpadActivity` that sends relative input) and/or an IME surface.
- **Refresh rate:** match the display (up to 120 Hz) when the session is interactive, and drop to 60 Hz after 2 s of idle (no damage) to save power.

### 6.13 Session lifecycle and power
- **States:** `Stopped → Starting → Running ⇄ Hidden → (Frozen) → Running`, plus `Stopping → Stopped`, and `Crashed` with its reason.
- **Hidden** (Activity not visible): no frame callbacks; audio continues; the FGS notification stays.
- **Frozen** (optional, after a configurable delay, default 5 min hidden):
  - proot: `SIGSTOP` proot itself first, then every thread of every guest process (`tgkill`; found by parent pid in `/proc`). A process-directed `SIGSTOP` is not enough under ptrace: one thread takes it into a tracing stop and the others keep running while the tracer is stopped ([M3 device findings](docs/spikes/M3-device-findings.md) §10). Thaw: `SIGCONT` the guests, then proot.
  - AVF: pause the VM if the API supports it, else leave it running with vCPU throttling.

  Thaw on return. KWin and Plasma survive because no compositor messages are lost; the host buffers input-free state only.
- **Stop:** request a graceful logout through the agent and wait up to 10 s, then `SIGTERM` the proot tree (or a VM shutdown), then `SIGKILL` (or VM kill).
- **App process death** (OOM or kill): the next launch detects a stale session (lock file with PID), cleans up sockets and FIFOs, and offers restart. User data is safe. A crash report (last 2000 log lines) is saved to `filesDir/crashes/`.
- **Memory pressure:** on `onTrimMemory` levels signalling pressure while hidden, the agent closes idle helper processes (e.g. `kded` modules that can be unloaded) and the host freezes the session early instead of waiting for the delay.
- **Battery:**
  - When idle, the host does no work: no polling, an event-driven `epoll` loop, Choreographer callbacks only while frames are pending.
  - The agent sets KWin's `[Compositing] LatencyPolicy` and turns off animations when Android Battery Saver is on (pushed through `PowerManager`).

### 6.14 Security and permissions
- Guest code runs under the app's own UID and SELinux domain. It gets no capability the app doesn't already have. AVF adds hypervisor isolation.
- **No TCP listeners.** All IPC uses Unix sockets inside the app's private directory, or vsock. Abstract-namespace sockets are forbidden.
- Image downloads MUST be signature-verified (minisign) before extraction. TLS only. Exception: **debug builds** may install a dev image from a file (a CI artifact zip checked against its `SHA256SUMS`, or a bare tarball). Release builds never offer this ([ADR-0009](docs/adr/0009-debug-image-sideload.md)).
- **Manifest permissions:**

  | Permission | Notes |
  |---|---|
  | `INTERNET` | |
  | `FOREGROUND_SERVICE` | |
  | `FOREGROUND_SERVICE_SPECIAL_USE` | |
  | `POST_NOTIFICATIONS` | runtime |
  | `RECORD_AUDIO` | runtime, optional |
  | `MANAGE_EXTERNAL_STORAGE` | optional, special access |
  | `WAKE_LOCK` | only during install/extraction |
  | `MANAGE_VIRTUAL_MACHINE`, `USE_CUSTOM_VIRTUAL_MACHINE` | declared; granted through adb **[SPIKE-3]** |

- The guest user has passwordless `sudo` (it is the user's own sandbox). This is documented, and a setting can turn it off.

### 6.15 Desktop-mode UX (Samsung DeX, Android desktop windowing, external displays)

The reference experience is Linux on DeX: a full Linux desktop in one native-feeling window. Requirements:

- **Window:**
  - `DesktopActivity` runs well as a resizable freeform window and full screen in **Samsung DeX** (Tab S9) and in **Android desktop windowing / connected displays** (Pixel 9).
  - It never restarts on DeX on/off, display moves, density changes or resizes. The `configChanges` from §6.1 apply, plus Samsung's DeX keep-alive manifest meta-data (exact keys confirmed in SPIKE-11).
  - Hovering the top edge offers a full-screen toggle (also on **F11**, intercepted before the guest).
- **Live resize:**
  - While the window is being dragged, the host scales the last frame with `ASurfaceTransaction_setScale`/`setCrop`, so there are no black bars and no stretching artifacts.
  - It sends KWin new output sizes at most every 33 ms, and the final size on release. KWin's real relayout replaces the scaled frame as soon as it arrives.
  - Target: no visible frame older than 100 ms during a resize drag.
- **Mouse:**
  - Every mouse button is consumed by the view: `onGenericMotionEvent` and `onTouchEvent` for `SOURCE_MOUSE`, including `BUTTON_SECONDARY`, `BUTTON_TERTIARY`, `BUTTON_BACK` and `BUTTON_FORWARD`.
  - A `KEYCODE_BACK` that comes from a mouse source is swallowed. **Right-click never navigates back**, which is a DeX default the app must override.
  - Hover, the high-resolution wheel and horizontal scroll all pass through.
- **Keyboard:**
  - Meta/Super, Alt+Tab, Alt+F4, Ctrl+Alt+T and Print Screen go to Plasma while the desktop is focused. Use the platform's shortcut-capture API (Android) and Samsung's DeX Meta-key capture mechanism (Tab S9); both are researched in SPIKE-9/11.
  - When capture is unavailable, an overlay hint offers the XKB remap fallback.
- **Drag-and-drop:** files dragged from Android apps or the DeX desktop onto the window (`View.setOnDragListener`, `DragAndDropPermissions`) are copied into `~/Downloads/Android/`. The agent highlights them in Dolphin and shows a notification.
- **Clipboard, sharing and URLs:** as in §6.9 and §6.11, seamless in both directions.
- **External monitor (Pixel 9 and Tab S9 DeX on a monitor):** the desktop can live on the external display while the tablet or phone acts as a touchpad and keyboard surface (§6.12).
- **Multiple instances:** not in v1. One session, one window.
- **Fast return:** switching back to the window shows the current desktop within 300 ms (§7). A cold start shows a branded splash with phase progress (from `burrow-bench` phases) instead of a black screen.

---

## 7. Performance budgets (targets, measured on the primary devices)

| Metric | Tab S9, proot, G2 (Turnip) | Pixel 9, AVF | Pixel 9, proot |
|---|---|---|---|
| Cold start (tap *Start* → Plasma panel visible) | ≤ 6 s | ≤ 10 s | ≤ 8 s |
| Warm re-attach (window reopened, session running) | ≤ 300 ms to first frame | ≤ 300 ms | ≤ 300 ms |
| Input-to-photon (tap → Konsole cursor move) at 120 Hz | ≤ 2 frames | ≤ 3 frames | ≤ 3 frames |
| Mouse cursor motion latency | system pointer sprite (no guest round trip) | same | same |
| Konsole full-screen scroll at native resolution | ≥ 110 fps (120 Hz panel) | ≥ 60 fps | ≥ 50 fps |
| KWin overview animation | no dropped frames at 120 Hz | ≥ 60 fps | ≥ 45 fps |
| Host work per frame (compositor + presenter) | ≤ 1 ms (zero-copy) | ≤ 3 ms | ≤ 3 ms |
| `stat()` latency, p50 (translated path) | T1 ≤ 4 µs / T0 baseline recorded | native | T1 ≤ 4 µs / T0 baseline recorded |
| Idle CPU (desktop visible, nothing animating) | ≤ 2% of one big core | ≤ 3% | ≤ 3% |
| Idle CPU (hidden, not frozen) | ≤ 0.5% | ≤ 1% | ≤ 0.5% |
| Guest RSS at idle (Plasma Desktop, Konsole open) | ≤ 1.0 GB (+ memfd cache if Strategy B) | VM ≤ 1.6 GB | ≤ 1.0 GB |
| Audio output latency | ≤ 40 ms | ≤ 60 ms | ≤ 40 ms |
| APK size / compressed image download | ≤ 30 MB / ≤ 700 MB | — / ≤ 750 MB | shared |

- **Gates for T1** (seccomp user notification, §6.3.2): at least a 3× improvement in p50 `stat` latency **and** at least 20% faster Plasma cold start compared with T0 on both primary devices. Otherwise T1 stays disabled.
- **Gate for G2 as default on the Tab S9:** it beats Tier S and G1 on every benchmark item, with no visual corruption in a 30-minute soak.
- The built-in **perf HUD** (overlay toggle) shows:
  - host fps and presented fps;
  - host frame cost and copy bytes per frame;
  - damage %;
  - the active exec strategy, translation tier (T0/T1) and graphics tier;
  - syscall-translation rate per second;
  - the guest's load average.

---

## 8. Repository layout and toolchain

```
/SPEC.md                    this document
/CLAUDE.md                  working rules for Claude Code
/docs/
  progress.md               milestone checklist with evidence links (kept current)
  spikes/SPIKE-n-*.md       spike reports (question, method, result, decision)
  adr/NNNN-*.md             architecture decision records
/android/                   Gradle project (settings.gradle.kts, gradle/libs.versions.toml)
  app/  runtime/  native/
/rust/                      single cargo workspace
  burrow-proto/             shared message types (no_std-friendly, postcard)
  burrow-compositor/        platform-agnostic compositor core (protocol state, damage, input model)
  burrow-android/           Android presenter, AAudio, JNI entry points → libburrow_host.so
  burrow-devhost/           desktop-Linux harness: runs the compositor core with a winit window or headless PNG output
  burrow-runtime/           proot launcher helpers, fake-/proc writer, image extractor (tar+zstd), minisign verify
  burrow-agent/             guest agent (aarch64-unknown-linux-gnu)
  burrow-ime/               guest input-method client
/third_party/
  proot/                    git submodule (termux/proot) + patches/
  waypipe/                  git submodule (AVF fallback)
  libslirp/                 git submodule (AVF networking)
/rootfs/
  build.sh                  mmdebstrap recipe (arm64, run under qemu-user-static/binfmt in CI)
  packages.txt  overlay/    files copied into the image (/etc/xdg, /usr/lib/burrow, …)
  debian/                   packaging for burrow-guest, burrow-mesa, (optional) kwin patch
  vm/                       kernel config, initramfs scripts for the AVF image
/ci/                        GitHub Actions workflows and helper scripts
```

**Toolchain (pin exact versions in repo files when created):**
- JDK 21, latest stable AGP and Gradle, Kotlin 2.x, Compose BOM.
- Android NDK r28 or later (16 KB-aligned by default). Rust stable with `cargo-ndk` and targets `aarch64-linux-android`, `aarch64-unknown-linux-gnu` and `x86_64-unknown-linux-gnu` (tests).
- Debian container (testing, same snapshot as the image) for `rootfs/` and guest crates (cross-compile with `gcc-aarch64-linux-gnu`, or build natively under qemu).

**Licensing.** Burrow's own code is under **GPL-3.0-or-later** (O1, decided; `LICENSE`). proot is GPL-2.0, shipped as a separate executable. libslirp is BSD-3. waypipe is GPL-3.0. Mesa is MIT. Guest packages keep their Debian licenses. The image ships `/usr/share/doc/*/copyright`, and the app has an "Open-source licenses" screen.

---

## 9. Build and CI

- **Workflows**
  1. `rust.yml`: fmt, clippy (`-D warnings`), unit tests for all crates on x86_64, cross-build check for the Android and guest targets.
  2. `android.yml`: `./gradlew lint testDebugUnitTest assembleDebug`. Checks 16 KB ELF alignment of every packaged `.so` (script: `ci/check-elf-align.sh` using `llvm-readelf -l`). Enforces the APK size budget.
  3. `integration.yml`: the **devhost integration test** (§10.2).
  4. `rootfs.yml` (manual / tag): build the rootfs tarball and VM images, sign the manifest (key from a CI secret), upload to the `images` release (§6.5).
- **Reproducibility:** `SOURCE_DATE_EPOCH` for `mmdebstrap`. Snapshot the Debian mirror (`snapshot.debian.org` timestamp recorded in `manifest.json`).
- **Debug APKs** are uploaded as workflow artifacts. Release APKs are signed with a key from CI secrets (out of scope for the implementer to create).

---

## 10. Testing strategy

There is **no Android device in the cloud development environment**. The design therefore puts as much as possible in code that runs on desktop Linux.

### 10.1 Unit tests
- `burrow-compositor`: protocol conformance per global (bind, versions, error paths), damage accumulation, the input state machine (touchpad gestures from recorded `MotionEvent` traces stored as JSON fixtures), and keymap generation.
- `burrow-proto`: round-trip and version negotiation.
- `burrow-runtime`: extraction (symlinks, hard links, modes, path traversal rejection), minisign verification, proot argv construction, fake-`/proc` file formats.
- Kotlin: capability-selection logic, the session state machine, and the image manager (with a fake HTTP server).

### 10.2 Devhost integration test (CI, x86_64)
1. Start `burrow-devhost --headless --size 1920x1080 --socket $XDG_RUNTIME_DIR/burrow-0`.
2. In a Debian testing container (x86_64, same snapshot and package set): `WAYLAND_DISPLAY=burrow-0 dbus-run-session startplasma-wayland` with Tier S env.
3. Wait for `SessionReady` from a real `burrow-agent` instance.
4. Take screenshots through `devhost --screenshot`. Assert the panel region is non-uniform, then simulate a click on the app launcher through injected input and assert the launcher popup appears (a pixel diff past a threshold).
5. Clipboard round-trip through the agent; IME commit of "héllo 漢字" into Kate (verify through Kate's D-Bus `document.text()`).

This proves the KWin-nested, agent, IME and clipboard paths without a phone.

### 10.3 On-device tests (manual or in a device farm; checklist in `docs/progress.md`)
- An Android instrumented test (`connectedAndroidTest`) that installs a **tiny test rootfs** (busybox + `foot` + `weston-simple-shm`, ~20 MB, built by `rootfs/build-test.sh`) and checks proot exec, the Wayland connection, a first frame, rotation and stop.
- A manual matrix per milestone on **both primary devices** (Tab S9 in tablet mode and DeX; Pixel 9 on AVF and proot), recorded with perf HUD and `burrow-bench` numbers. Secondary devices are checked before releases.
- `exec-probe` and `sigsys-probe` run in the instrumented test on every device in the matrix.

---

## 11. Milestones

Each milestone ends with its acceptance criteria met **and evidence recorded** in `docs/progress.md`: test names, CI links, screenshots, or the device-test notes the human runs on hardware. **Acceptance is checked on both primary devices** (Tab S9 and Pixel 9) unless a criterion names one. A milestone needing device verification is "done pending device check" until a human confirms it.

Order rationale: get proot working on both devices first, then the Tab S9 fast path, then the Pixel AVF path. **M5 (GPU on Adreno) runs before M4** (owner's choice, [ADR-0014](docs/adr/0014-gpu-on-adreno-before-input-ux.md)); M3's remaining items (app-kill recovery, device acceptance) continue alongside.

### M0: Feasibility spikes
Write a `docs/spikes/SPIKE-n-*.md` report for each spike in §12, ending with GO, NO-GO or a modified plan. Spikes that need a device produce **ready-to-run test APKs and step-by-step instructions** for the human, plus any part that can be checked on desktop Linux.

**Acceptance:**
- All spike reports exist.
- SPIKE-1 names the working exec strategy for **each** primary device. A NO-GO is not acceptable here: if Strategy A fails, Strategy B must be prototyped until it works.
- SPIKE-2, 5 and 6 are GO or have a documented workaround.
- The SIGSYS handler (§6.3.1) passes `ci/sigsys-sim.sh`.
- AVF, G2 and T1 spikes MAY stay open.

### M1: App skeleton, image pipeline, proot "hello"
- Gradle project, the three modules, Compose UI (onboarding, home, logs), `SessionService`, capability probe and report.
- Rust workspace scaffold; `libburrow_host.so` loads through JNI; CI workflows 1 and 2; `burrow-bench` scaffold.
- `rootfs/build-test.sh` plus `rootfs/build.sh` (testing snapshot base with no Plasma yet); manifest signing; downloader with resume and verification; extractor (read-only modes for ELF files).
- proot submodule plus the SIGSYS handler patch and generated policy table (§6.3.1); exec strategy A, and B as optional fallback (§6.3), with the probe; `sigsys-probe` and `exec-probe` in the test rootfs.
- `ProotRuntime` launches `/bin/bash -lc 'uname -a; cat /etc/os-release'` and streams the output to the Logs screen.

**Acceptance:**
- Unit tests and `ci/sigsys-sim.sh` pass.
- On the Tab S9 and the Pixel 9, the instrumented test runs `uname`, `sigsys-probe` and `exec-probe` (with the device's selected strategy) through proot, and no process dies of SIGSYS. Strategy B is run and reported, but not required (ADR-0006).
- The ELF alignment check passes; APK ≤ 30 MB.

### M2: Host compositor MVP
- Compositor core, `wl_shm` path, Smithay xdg-shell, `wl_seat` with keyboard (hardware), pointer (absolute, with the system `PointerIcon` cursor) and touch (direct).
- `ASurfaceControl` presenter with damage copy, Choreographer pacing, presentation feedback (no GLES fallback, ADR-0007).
- Subsurfaces, each on its own child `ASurfaceControl` (KWin's overlay layers, §6.6).
- `burrow-devhost` (winit plus headless).

**Acceptance:**
- On both devices, `foot` and `weston-simple-shm` from the test rootfs render and take keyboard, mouse and touch input.
- On devhost, protocol unit tests and a headless screenshot test with `foot` pass.
- Rotation and freeform resize relayout `foot`.
- `weston-subsurfaces` renders correctly, and each subsurface is its own `ASurfaceControl` (checked with `dumpsys SurfaceFlinger`).

### M3: Plasma on proot (Tier S)
- Full image with Plasma and pre-built caches (§6.3.2 layer 1).
- `burrow-guest` `.deb`, `session-start`, the agent's `Hello`/`SessionReady`/lifecycle.
- Nested KWin, Xwayland, Desktop and Mobile shell selection.
- Fake `/proc`, DNS, the process-count trims, the phantom-process gate with its fix-it card (ADR-0013), Samsung onboarding steps (§12, "Other risks").

**Acceptance:**
- §10.2 steps 1–4 pass in CI.
- On both devices, the panel appears (cold-start time recorded with the `burrow-bench` phase split).
- Konsole, Dolphin, System Settings and an Xwayland app (`xeyes` or `xterm`) work.
- A scrolling Konsole goes onto an overlay layer (ADR-0005 Stage A.2), and `burrow-bench` records KWin's steady CPU with overlays on and off.
- `apt install` of a new package works.
- Stop, restart and app-kill recovery work.

### M4: Input and DeX-grade UX
- Touchpad mode with gestures, tablet mode, S Pen and stylus, pointer capture with relative pointer, physical touchpad gestures.
- System-shortcut and Meta capture (per SPIKE-9/11).
- IME through `burrow-ime`, clipboard sync, open-URL, share to and from Android, drag-and-drop in.
- Everything in §6.15: right-click handling, live-resize scaling, DeX keep-alive, full-screen toggle.

**Acceptance:**
- §10.2 step 5 passes.
- The device checklist covers each input mode, CJK IME input, copy-paste in both directions and drag-and-drop.
- In Samsung DeX: right-click opens Plasma context menus (never Back), Meta opens the Plasma launcher, and toggling DeX on and off 10 times keeps the session alive.
- Freeform live resize meets the §6.15 target.

### M5: Zero-copy GPU on Adreno (Tab S9)
- Burrow Mesa build (Turnip KGSL + Zink) and apt repository.
- G1 for Adreno, then G2 per SPIKE-8: host-allocated AHBs, KWin on the GPU, direct `setBuffer` presentation.
- Tier microbenchmark and auto-selection.

**Acceptance:**
- On the Tab S9, G2 meets the §7 G2 gate and the Tab S9 budget column (scroll, overview, host frame cost).
- `glmark2-es2-wayland` and `vkcube` run, with results recorded.
- A 30-minute soak shows no corruption.

### M6: Audio
PipeWire pipe-tunnel sink and source, AAudio bridge, audio focus, latency modes.

**Acceptance:**
- The latency budget is measured on both devices (loopback method documented).
- The 10-minute no-underrun test passes.

### M7: Thin proot: translation fast path and startup
- proot canonicalization cache and `process_vm_*` argument access (T0 improvements).
- T1 seccomp-user-notification translator (per SPIKE-10).
- In-process SIGSYS handler in T1.
- Cold-start profiling and fixes.

**Acceptance:**
- `burrow-bench` before/after numbers on both devices are committed to `docs/perf/`.
- The §7 cold-start budgets for proot are met.
- T1 is enabled by default only where its gates pass.
- The full M3 and M4 acceptance suite still passes with T1 on.

### M8: AVF backend (Pixel 9, Android 16+)
- VM image build, `AvfRuntime`, vsock control channel and audio, waypipe display fallback, slirp networking, virtio-gpu G2 if SPIKE-4 is GO.

**Acceptance:**
- On the Pixel 9 with permissions granted through adb, Plasma boots in the VM within budget; network, audio, clipboard and IME work.
- Auto-selection prefers AVF when it is healthy and falls back to proot on a failed test boot.
- On the Tab S9 the AVF option is correctly reported as unavailable.

### M9: GPU on Mali under proot (Pixel 9)
- Host-side `virglrenderer` (Venus) on the Android Vulkan driver, Venus over vtest in the guest (G1), then the AHB-presented variant if SPIKE-12 is GO.

**Acceptance:** on the Pixel 9 under proot, the selected tier matches or beats Tier S on the benchmark (otherwise S is selected automatically); results recorded.

### M10: Display, convergence and power
- External-display move with phone/tablet-as-touchpad, fractional scale UI, refresh-rate policy, freeze/thaw, battery-saver integration, UPower bridge, notification mirroring.

**Acceptance:**
- All §7 idle-CPU budgets are met.
- An external-monitor session runs 1 h without a crash on each device.
- Freeze/thaw is tested 50 times in a row without session loss.

### M11: Hardening and release
- Crash reports, home export and import, "reinstall base, keep home", licenses screen, F-Droid metadata, release workflow, user docs (`docs/user-guide.md`, including the Samsung and Pixel setup pages), a known-issues list.

**Acceptance:** a release candidate is built from a tag with a signed image manifest; a fresh-install-to-desktop run passes on both primary devices.

---

## 12. Risks and spike register

| ID | Question | Why it matters | Method | Fallback if NO-GO |
|---|---|---|---|---|
| **SPIKE-1** | Which exec strategy (§6.3: A = direct mmap from read-only rootfs files, B = memfd substitution) works at our `targetSdk` on the **Tab S9 (One UI 7/8)** and the **Pixel 9 (Android 16+)**? | proot is mandatory (G1) | Test APK runs `exec-probe` under each strategy: `/bin/true`, `bash`, `python3`, a `dlopen`-heavy Qt app; check logcat for `avc: denied` | There is no "unsupported" outcome. If B is also blocked, look for another executable mapping source the app domain may use (e.g. `ashmem`/`ASharedMemory` regions, which are also memfd-based on recent kernels) and write an ADR. Lowering `targetSdk` is impossible (it must be ≥ `minSdk`) |
| **SPIKE-2** | Which syscalls does a Plasma session hit that the Android app seccomp filter traps, and which of them need *emulation* rather than `-ENOSYS`? | The catch-all handler is required anyway (§6.3.1). This spike fills its policy table | Run `sigsys-probe` and a full Plasma session with `BURROW_SIGSYS_LOG=1` on the device; collect the first-occurrence log | Add emulations to the policy table one by one |
| **SPIKE-3** | Feasibility is **confirmed by prior art** (a third-party app boots custom AVF VMs on Android 16+ after `pm grant`). Still open: the exact API surface and configuration for a Linux kernel+initrd+disk VM, and which devices advertise support | The whole AVF backend | Test APK on an Android 16+ Pixel 8/9 or tablet: boot to a vsock `Hello` | AVF off on that device; proot remains the default |
| **SPIKE-4** | Does AVF expose virtio-gpu or display (cross-domain or gfxstream) to custom VMs? | G2 under AVF | Same APK with a GPU config | waypipe + Tier S inside the VM |
| **SPIKE-5** | Do Debian arm64 binaries (and Burrow-built ones) load on 16 KB-page kernels under proot? | Pixel 16 KB mode and future devices | Boot a Pixel 8+ with 16 KB pages (developer option); run the test rootfs plus a Plasma start; scan the image with `readelf` for `p_align < 0x4000` | Rebuild the offending packages with `-z max-page-size=65536` in the Burrow repo |
| **SPIKE-6** | Does nested `kwin_wayland` follow host `xdg_toplevel` configure sizes (rotation, resize) and honor fractional scale? | Rotation and resize UX | devhost: resize the headless output and check KWin's output geometry over D-Bus | Restart KWin's output via `kscreen-doctor` from the agent, or patch KWin |
| **SPIKE-7** | Does G1 (GPU render + shm readback) beat Tier S for the Plasma workload on Adreno and Mali? | Tier choice | Benchmark on reference devices | Keep S as the default; offer G1 only for GL-heavy apps through a per-app env wrapper |
| **SPIKE-8** | Smallest route to zero-copy KWin GL under proot on Adreno 740 (KWin patch vs GBM shim; AHB→dmabuf import into Turnip; linear first, then UBWC layout from gralloc metadata) | Tab S9 headline performance | Prototype on the Tab S9 | Stay on G1 or S on the Tab S9 and keep investigating. This is the top performance item |
| **SPIKE-9** | Which API lets a full-screen or freeform app capture system keyboard shortcuts (Meta, Alt+Tab) on stock Android 16+ (Pixel 9)? | Desktop keyboard UX | Read the platform docs; build a test activity | Document remapping (e.g. CapsLock → Meta in XKB options) |
| **SPIKE-10** | Does the T1 translator work for Android apps? It needs `SECCOMP_FILTER_FLAG_NEW_LISTENER`, `NOTIF_ADDFD` with `FLAG_SEND`, `pidfd_getfd` and `process_vm_writev` on the Tab S9 and Pixel 9 kernels and SELinux policy. What speedup does it give? | Thin layer (G0) | Prototype with `stat`/`open` microbenchmarks, then a Plasma cold start | Stay on T0 with the canonicalization cache |
| **SPIKE-11** | Samsung DeX / One UI specifics on the Tab S9: the exact keep-alive meta-data, the Meta-key capture mechanism, right-click-as-Back suppression, DeX on/off behavior, freeform resize events, and how "Sleeping apps" and battery limits treat a foreground service | DeX-grade UX (G9) | Test activity on the Tab S9 in tablet mode and DeX, with a keyboard and mouse | Document the gaps; keep the overlay fallbacks |
| **SPIKE-12** | Under proot on Mali (Pixel 9), can host-side `virglrenderer` (Venus on Android Vulkan) allocate guest render targets as AHBs and present them directly? | Pixel 9 proot GPU performance | Prototype after M9's G1 | Stay on G1 (readback) or S |

**Other risks**
- **Phantom-process kills:** prevented by requiring the limit off before the proot desktop starts (ADR-0013), plus process trimming. AVF avoids it.
- **Samsung-specific (Tab S9):**
  - One UI **Auto Blocker** blocks sideloaded installs and USB commands until it is turned off.
  - **Sleeping apps / Deep sleeping apps** and battery "Optimized" mode can kill the session.

  Onboarding detects Samsung devices and walks the user through: battery set to *Unrestricted*, Burrow excluded from sleeping apps, and the phantom-process toggle. Samsung's AVF support for third-party VMs is assumed absent; the probe decides.
- **OEM battery killers** (aggressive OEMs): link to per-OEM guidance; FGS plus "unrestricted battery" prompt (`ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS` is optional and needs justification).
- **Image size growth:** CI enforces the budget.

---

## 13. Open questions (for the product owner)
- **O1 (decided, M1):** Burrow's own code is GPL-3.0-or-later, which suits proot and waypipe.
- **O2 (decided, M1):** name Burrow, application ID `dev.burrow.desktop`.
- **O3 (decided, M1):** the image defaults to a pinned Debian testing snapshot (ADR-0003), because fractional scaling needs KWin ≥ 6.7 (SPIKE-6).
- **O4 (decided, M3):** the full image ships Konsole, Dolphin, Kate and System Settings only. No browser, which would add ~250 MB (ADR-0009).
- **O5:** Telemetry: proposed **none**. Crash reports stay local and are shared manually.

---

## 14. Alternatives considered and future work
- **VNC or X11-in-app (Termux:X11 style):** rejected for v1. Wayland plus `ASurfaceControl` gives fewer copies and real frame pacing.
- **QEMU TCG:** too slow. **chroot/root:** excluded by G1.
- **Samsung's Linux on DeX approach** (an LXD container through a privileged Samsung component): not available to third-party apps. Burrow reproduces the UX unprivileged.
- **LD_PRELOAD / fakechroot-style path translation instead of proot:** rejected. `ld.so`'s own file opens can't be interposed, and static or Go binaries bypass libc. The T1 seccomp-notify path gets most of the speed without those gaps.
- **Host compositor as Plasma's compositor (no KWin):** rejected. Plasma needs KWin.
- **Writing a custom KWin backend:** deferred. The nested `wayland` backend is enough, and SPIKE-8 may add a small patch.
- **Future:**
  - rootless mode (each Linux toplevel as an Android freeform window, using a host-side WM instead of KWin, e.g. for single-app sessions);
  - FEX-Emu for x86_64 Linux apps;
  - gamepad forwarding;
  - multiple images or distros;
  - Android 16+ AVF features as they become available to third-party apps.

---

## Appendix A: Host compositor protocol checklist

| Global | Version | Tier | Notes |
|---|---|---|---|
| `wl_compositor` | 6 | all | |
| `wl_subcompositor` | 1 | all | KWin's overlay layers (§6.6) |
| `wl_shm` | 2 | all | ARGB8888, XRGB8888, ABGR8888, XBGR8888 |
| `wl_output` | 4 | all | name and description; one output |
| `zxdg_output_manager_v1` | 3 | all | |
| `xdg_wm_base` | 6 | all | fullscreen toplevel, popups, `wm_capabilities` |
| `wl_seat` | 9 | all | pointer, keyboard, touch |
| `wl_data_device_manager` | 3 | all | in-compositor only; host sync goes through the agent |
| `wp_viewporter` | 1 | all | |
| `wp_fractional_scale_manager_v1` | 1 | all | |
| `wp_presentation` | 1 | all | real timestamps from `ASurfaceTransaction` stats |
| `zwp_relative_pointer_manager_v1` | 1 | all | |
| `zwp_pointer_constraints_v1` | 1 | all | |
| `zwp_pointer_gestures_v1` | 3 | all | swipe, pinch, hold |
| `zwp_tablet_manager_v2` | 1 | all | stylus |
| `zxdg_decoration_manager_v1` | 1 | all | always server-side / none (fullscreen) |
| `xdg_activation_v1` | 1 | all | |
| `wp_cursor_shape_manager_v1` | 1 | all | maps to `PointerIcon` when no cursor surface |
| `zwp_linux_dmabuf_v1` | 4 | G2 | host-allocated AHB-backed buffers |
| `wp_linux_drm_syncobj_manager_v1` | 1 | G2 (optional) | explicit sync if supported |

## Appendix B: Android keyCode → evdev (soft-key path)
Used only for IME-generated `KeyEvent`s with no scancode. Implement as a static table in `burrow-compositor/src/input/keymap.rs`. At minimum it covers:
- `KEYCODE_A..Z`, `0..9`, `ENTER`→28, `DEL`→14 (Backspace), `FORWARD_DEL`→111, `TAB`→15, `SPACE`→57, `ESCAPE`→1, `DPAD_*`→103/108/105/106, `MOVE_HOME`→102, `MOVE_END`→107, `PAGE_UP`→104, `PAGE_DOWN`→109;
- modifiers (`SHIFT_LEFT`→42, `CTRL_LEFT`→29, `ALT_LEFT`→56, `META_LEFT`→125);
- `F1..F12`;
- punctuation per the US layout.

Unit-test every entry.

## Appendix C: CapabilityReport (JSON)

```json
{
  "schema": 1,
  "device": {"manufacturer": "", "model": "", "soc": "", "sdkInt": 37, "pageSize": 4096, "kernel": ""},
  "cpu": {"cores": 8, "big": 1, "mid": 3, "little": 4},
  "memoryMb": 12288, "freeStorageMb": 40000,
  "gpu": {"vendor": "Qualcomm", "renderer": "Adreno (TM) 740", "vulkanApi": "1.3", "kgslAccessible": true},
  "avf": {"present": true, "protectedVm": true, "nonProtectedVm": true,
           "permissionsGranted": false, "customImageBoot": "untested|ok|failed", "virtioGpu": "unknown"},
  "proot": {"execStrategy": "A|B", "translationTier": "T0|T1", "sigsysPolicyApi": 37},
  "selection": {"backend": "proot", "backendReason": "AVF permissions not granted",
                "graphicsTier": "S", "tierReason": "benchmark pending"}
}
```

## Appendix D: Guest session environment (proot)

```
XDG_RUNTIME_DIR=/run/user/1000      XDG_SESSION_TYPE=wayland   XDG_CURRENT_DESKTOP=KDE
WAYLAND_DISPLAY=burrow-0            # host socket, inside $XDG_RUNTIME_DIR
BURROW_CONTROL=/run/user/1000/burrow/control.sock
BURROW_GPU_TIER=S|G1                # asked by the host; session-start checks G1 and may fall back (ADR-0014)
BURROW_KWIN_SURFACELESS=1           GALLIUM_DRIVER=llvmpipe     # Tier S; G1: GALLIUM_DRIVER=zink MESA_VK_WSI_DEBUG=sw (ADR-0005, -0014)
LP_NUM_THREADS=<big+mid cores>      QT_QUICK_BACKEND=<software|unset per SPIKE-7>
PLASMA_USE_QT_SCALING=1
GLIBC_TUNABLES=glibc.pthread.rseq=0 # rseq is blocked by Android's filter (SPIKE-2); avoids a trap per thread
LANG/LC_*=<Android locale>          TZ=<Android timezone>
```
