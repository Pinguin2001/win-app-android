# Progress

Status legend: ☐ not started · ◐ in progress · ☑ done (evidence linked) · ⧗ done, pending device check

## M0: Feasibility spikes
Device runs for every ⧗ item: [docs/spikes/DEVICE-RUN.md](spikes/DEVICE-RUN.md) (spike APK `dev.burrow.spikes`).

| Spike | Status | Report | Decision / evidence |
|---|---|---|---|
| SPIKE-1 proot exec strategy (A direct / B memfd) per primary device | ⧗ | [SPIKE-1](spikes/SPIKE-1-exec-strategy.md) | B prototyped (`patches/proot/0002`). On a noexec rootfs: A fails, B passes 5/5 workloads, memfd pages shared ([evidence](spikes/evidence/spike1/exec-sim-noexec.txt)). Per-device strategy pending |
| SPIKE-2 seccomp syscall gaps | ☑ (device log ⧗) | [SPIKE-2](spikes/SPIKE-2-sigsys.md) | GO. `ci/sigsys-sim.sh` PASS: 0 SIGSYS deaths for API 35/36/main ([evidence](spikes/evidence/spike2/sigsys-sim-x86_64.txt)). Signal fix: `patches/proot/0003` (M1) |
| SPIKE-3 AVF custom VM from third-party app | ⧗ (open) | [SPIKE-3](spikes/SPIKE-3-avf-custom-vm.md) | API-surface probe in the APK; boot test at M8 |
| SPIKE-4 AVF virtio-gpu for custom VMs | ☐ (open) | [SPIKE-4](spikes/SPIKE-4-avf-gpu.md) | Deferred to M8 |
| SPIKE-5 16 KB page size | ☑ (runtime ⧗) | [SPIKE-5](spikes/SPIKE-5-16k-pages.md) | GO: 3054 guest ELF files, 0 below 0x4000 ([evidence](spikes/evidence/spike5-elf-align.txt)); APK 4/4 aligned (`ci/check-elf-align.sh`). Pixel 16 KB boot pending |
| SPIKE-6 nested KWin resize/scale | ☑ | [SPIKE-6](spikes/SPIKE-6-nested-kwin.md) | GO with KWin ≥ 6.7 ([evidence](spikes/evidence/spike6/kwin-6.7-fractional.txt), [screenshot](spikes/evidence/spike6/nested-kwin-freeform.png)); KWin 6.3 integer scale only → ADR-0003 (proposed), O3 |
| SPIKE-7 G1 vs S benchmark | ☐ (open) | [SPIKE-7](spikes/SPIKE-7-g1-vs-s.md) | Deferred to M5/M9 |
| SPIKE-8 KWin GL under proot (Tab S9, Adreno 740) | ◐ Stage A ☑ desktop, device ⧗; Stage B ☐ (M5) | [SPIKE-8](spikes/SPIKE-8-zero-copy-adreno.md) | KWin 6.8 has no QPainter → patch `patches/kwin/0001` ([ADR-0005](adr/0005-kwin-6.8-gl-without-render-node.md)). Plasma 6.8.4 composites on llvmpipe and Zink without a render node; scale ok. Patch `0002` (Stage A.2) puts fast-updating client shm buffers on overlay layers: steady scrolling Konsole, KWin CPU on llvmpipe 15.9 % → 1.4 %, on Zink 19.9 % → 1.2 % (6.7 QPainter: 3.2 %; at scale 1.5: 1.4 % vs 4.8 %); gate in `ci/build-kwin.sh test` ([overlay screenshot](spikes/evidence/bakeoff/steady-overlay-konsole-gl-zink.png)) ([table](spikes/evidence/bakeoff/summary.md), [screenshot](spikes/evidence/bakeoff/shot-arch-native-plasma-gl-llvmpipe.png)) |
| SPIKE-9 system shortcut capture (stock Android 16+) | ⧗ | [SPIKE-9](spikes/SPIKE-9-shortcut-capture.md) | Input & DeX lab ready |
| SPIKE-10 T1 seccomp user-notification translator | ⧗ (open) | [SPIKE-10](spikes/SPIKE-10-t1-user-notif.md) | Features OK on desktop. stat p50: T0 33.5 µs, T1 18.5 µs, T1+sync 6.0 µs; pinned T0 8.9 µs ([evidence](spikes/evidence/spike10/unotif-bench-x86_64.txt)). Co-location finding → M7 |
| SPIKE-11 Samsung DeX / One UI specifics (Tab S9) | ⧗ | [SPIKE-11](spikes/SPIKE-11-samsung-dex.md) | Input & DeX lab ready |
| SPIKE-12 Venus AHB presentation on Mali (Pixel 9, proot) | ☐ (open) | [SPIKE-12](spikes/SPIKE-12-venus-ahb-mali.md) | After M9 G1 |

**Base-image bake-off (input to O3 / ADR-0003)** ([report](spikes/BAKEOFF-base-image.md), [table](spikes/evidence/bakeoff/summary.md)):
- [x] Debian testing vs Alpine 3.25 vs Arch, same package set, x86_64: size, fractional scale, Plasma start, apps start (native and proot), path-syscall counts. Debian is smallest (482 MiB zstd) and lowest CPU; Alpine ~1.9× Debian's native CPU.
- [x] Found: KWin 6.8 has no QPainter compositing, so unpatched 6.8 cannot run nested in an app → ADR-0005 (KWin patch).
- [ ] Portal-free rerun of the apps workload (Alpine and Arch activate `xdg-desktop-portal`, Debian has none installed).
- [ ] Intermittent busy loop of `proot` + `plasmashell` + `kded6` with Plasma 6.8 under proot (SPIKE-8 finding 3) → investigate in M1.

**Carried into M3 (from SPIKE-8 testing):** session-start deletes stale QLockFiles (`~/.local/state/*.lock`) before starting Plasma. After an app kill, a reused PID makes plasmashell wait forever.

**Carried into M2 (from ADR-0005 Stage A.2):** the host maps each KWin subsurface (overlay layer) to its own child `ASurfaceControl` with a per-layer damage-copy swapchain (SPEC §6.6, M2 acceptance).

**M0 acceptance (SPEC §11)**
- [x] All spike reports exist (`docs/spikes/SPIKE-1…12`).
- [ ] SPIKE-1 names the working exec strategy for each primary device: **Tab S9: Strategy A** (M1 runs 1–3); Pixel 9 ⧗ pending device check. B is optional since [ADR-0006](adr/0006-strategy-b-optional.md).
- [x] SPIKE-2, 5 and 6 are GO or have a documented workaround (SPIKE-6: KWin ≥ 6.7, or integer scale on 6.3).
- [x] The SIGSYS handler passes `ci/sigsys-sim.sh` ([evidence](spikes/evidence/spike2/sigsys-sim-x86_64.txt)).
- [x] AVF, G2 and T1 spikes MAY stay open: SPIKE-3/4/7/8/10/12 are open.

M0 is **done pending device check**: run [DEVICE-RUN.md](spikes/DEVICE-RUN.md) on the Tab S9 and the Pixel 9.

## Primary devices
- P1: Samsung Galaxy Tab S9 series (Snapdragon 8 Gen 2, Adreno 740): proot, tablet mode and DeX
- P2: Google Pixel 9 series (Tensor G4, Mali-G715): AVF and proot

## M1: App skeleton, image pipeline, proot "hello" (⧗ done pending device check, 2026-12-16)
M1 is **done pending device check**: the instrumented test on the Tab S9 (the in-app probes already pass there) and the Pixel 9 run ([steps](#m1-app-proot-hello-and-acceptance-probes-tab-s9-first-then-pixel-9)). M2 starts on that basis (CLAUDE.md rule 1).
Decisions taken at the start: O1 GPL-3.0-or-later (`LICENSE`), O2 `dev.burrow.desktop`, O3 Debian testing snapshot ([ADR-0003](adr/0003-base-image-kwin-6.7.md), accepted). Work order: the device path first (proot `uname`, `sigsys-probe`, `exec-probe` in the real app), then the image pipeline, CI and `burrow-bench`.

**Scope (SPEC §11 M1)**
- [x] proot signal fix (`patches/proot/0003`); `sigsys-probe` gained `EINTR`, `SA_RESTART` and signal-race checks ([SPIKE-2](spikes/SPIKE-2-sigsys.md) finding 1, [evidence](spikes/evidence/spike2/sigsys-sim-x86_64.txt)).
- [x] Rust workspace: `burrow-runtime` (proot argv, extractor, minisign/manifest, atomic install), `libburrow_host.so` (JNI), `burrow-bench` scaffold. 15 tests.
- [x] Gradle `:app`, `:runtime`, `:native`; Compose onboarding, Home, Report, Logs; `SessionService` (specialUse); capability probe and report; exec-strategy probe with cache; `ProotRuntime` runs `bash -lc 'uname -a; cat /etc/os-release'` into Logs. 14 Kotlin unit tests.
- [x] `rootfs/build-test.sh`: 4.1 MB test rootfs with `sigsys-probe`, `exec-probe`, `burrow-bench` (bundled in debug APKs).
- [x] Desktop simulation of the device path: `ci/proot-hello-sim.sh` PASS (7/7 runs: hello, exec-probe A+B, sigsys-probe root+user, bench A+B).
- [x] `rootfs/build.sh --profile base` (snapshot 20261215T000000Z, `mmdebstrap` in the `rootfs/Dockerfile.builder` container): **36.8 MB** `.tar.zst`, 202 MB unpacked, 11 requested / 102 installed packages; `user` uid 1000 with passwordless sudo, `sources.list` on the snapshot. Installs with `burrow-rt install` (5514 files, 787 ELF). SPIKE-5 rerun on the testing closure: `check-guest-elf-align.py --min 0x4000` → 788 ELF files, all at 0x10000, 0 below 16 KB.
- [x] Manifest signing (`--sign KEY`, password from `BURROW_MINISIGN_PASSWORD`); checked with a throwaway password-protected key (`minisign -V` OK). The release key is the user's (steps below); until `rootfs/minisign.pub` exists, builds have downloads switched off and tests use `rust/burrow-runtime/testdata/test.pub`.
- [x] Downloader (`Downloader.kt`: `.part` + ETag, `Range`/`If-Range`, 200/206/416, size bound, backoff 1–8 s, no retry on 4xx except 408/429) and `ImageUpdater` (signed manifest → `minAppVersion` → download → SHA-256 → install); `ImageDownloadWorker` (WorkManager, dataSync foreground, pause/resume, unique work). Tests: `DownloaderTest` (7: resume, ETag change restarts, 416, size bound, retries), `ImageUpdaterTest` (4: install, bad signature, hash mismatch deletes the file, too-old app). Kotlin total 25/25.
- [x] Extractor keeps the sticky bit on directories and drops setuid/setgid (`extracts_files_links_and_modes`).
- [x] **Tab S9 run 1** ([evidence](spikes/evidence/m1/tab-s9-run1.txt)): image install 67 ms; Strategy A works; `hello` OK (kernel 5.15.197-android13, Debian forky); all 110 blocked syscalls handled, no SIGSYS death; `EINTR`/`SA_RESTART` OK. On-device T0 `burrow-bench` p50: stat 129 µs, open+close 87 µs, readlink 130 µs, exec 5.6 ms. Failures: **signal race 200/200 held back** → root cause the ART signal mask inherited by proot, fixed with `patches/proot/0004` (SPIKE-2 finding 6); **Strategy B exits 182** (loader `FATAL`), cause open; probes now rerun a failing strategy with `PROOT_VERBOSE=4` (`exec-probe-trace`, diagnostic, not counted).
- [x] **Tab S9 run 2** ([evidence](spikes/evidence/m1/tab-s9-run2.txt)): signal fix confirmed on the device: race **0/200** held back, both `sigsys-probe` runs PASS (13 s each, 55 s before). **5/6**; only Strategy B fails (exit 182; trace and `avc` lines requested). T0 p50: stat 125 µs, open+close 44 µs, readlink 126 µs, exec 5.2 ms.
- [x] CPU placement bench (measurement only; the owner chose it before M2): Home → *CPU placement bench* runs `burrow-bench` natively (`libburrow_bench.so`, new in the APK) and under proot, unpinned, per cluster and on one core (`taskset`); `PlacementBenchTest` (6). Desktop: one core makes proot `stat` 3.5× cheaper (47.1 → 13.5 µs). **Tab S9 (run 3): one core 31.4 µs vs 90.7 unpinned and 126.5 on the mid cluster (2.9–4×); exec 1.8 ms vs 5.4; the prime core is outside the app's cpuset** ([perf](perf/tab-s9-proot-t0.md), [log](spikes/evidence/m1/tab-s9-placement-run3.txt)). The bench now skips CPUs the app may not use.
- [x] `ci/arm64-vm.sh`: QEMU arm64 VM (Debian kernels 7.3.8 and 5.15.15, the Tab S9's series) running `sigsys-probe` under a static arm64 proot started with the ART signal mask: both PASS (110/110 handled, `SigBlk=0`, EINTR, SA_RESTART, race 0/200; [evidence](spikes/evidence/m1/arm64-vm.txt)). Debian's 16 KB-page kernel does not boot under QEMU TCG here, so 16 KB pages still need a device (SPIKE-5).
- [x] CI: `.github/workflows/rust.yml`, `android.yml` (lint, unit tests, debug/androidTest/release, ELF 16 KB check of every APK, release APK ≤ 30 MB via `ci/check-apk-size.sh`), `rootfs.yml` (manual or `image-*` tag: build, sign from secrets, verify against `rootfs/minisign.pub`, guest ELF scan, upload to the rolling `images` pre-release). Toolchain pinned in `rust/rust-toolchain.toml` (1.97.0). Green on GitHub since 431e7f3 (the first runs failed on the NDK path and arm64 libc headers); actions are pinned by major tag, not SHA.

**Acceptance (SPEC §11)**
- [x] Unit tests and `ci/sigsys-sim.sh` pass. Local: Rust 15/15, Kotlin 25/25, lint clean, `ci/sigsys-sim.sh` PASS. CI on 431e7f3: `rust` [run 49657085927](https://github.com/Pinguin2001/win-app-android/actions/runs/49657085927) and `android` [run 49657085921](https://github.com/Pinguin2001/win-app-android/actions/runs/49657085921) both green.
- [ ] ⧗ Tab S9 and Pixel 9: the instrumented test runs `uname`, `sigsys-probe` and `exec-probe` (selected strategy; B optional per [ADR-0006](adr/0006-strategy-b-optional.md)) through proot; no process dies of SIGSYS. **Tab S9: the in-app probes pass with Strategy A ([run 2](spikes/evidence/m1/tab-s9-run2.txt)); the instrumented test run is still pending.** Pixel 9 pending (after the Tab S9 work, by the owner's choice).
- [x] The ELF alignment check passes (`ci/check-elf-align.sh`: 4/4 at 0x4000); APK ≤ 30 MB (release 3.4 MB).

## M2: Host compositor MVP (Tab S9 done 2026-12-16; Pixel 9 pending device check)
Cadence chosen by the owner: an early APK as soon as `weston-simple-shm` shows on the Tab S9 through `ASurfaceControl` (no input yet), then keyboard, mouse and touch, then subsurfaces and rotation, each with its own APK.

**Scope (SPEC §11 M2)**
- [x] `burrow-compositor` core (Smithay 0.7.0, `wayland_frontend` only: pure-Rust server, the only native dependency is libxkbcommon). Globals: `wl_compositor` 6, `wl_subcompositor`, `wl_shm` 2 (ABGR/XBGR advertised besides ARGB/XRGB), one `wl_output` 4 + `zxdg_output_manager_v1` 3, `xdg_wm_base` 6, `wl_seat` 9 (keyboard, pointer, touch), `wl_data_device_manager` 3, `wp_viewporter`, `wp_fractional_scale_v1`, `wp_presentation` (CLOCK_MONOTONIC). Window model per §6.6: one fullscreen toplevel configured in logical units (physical / scale, truncated), `wl_output.scale` 1 + fractional scale, further toplevels stacked, popups placed by their positioner.
- [x] Scene → `Presenter` trait: every mapped surface (toplevel, subsurface, popup) is its own layer with a stable id, destination rectangle (physical), source crop (buffer pixels), opacity, and the shm pixels plus damage **only when it changed** (damage since the presenter last saw that layer, in buffer pixels). KWin's ≤ 1 px rounding gap is presented 1:1 without resampling. Frame callbacks and presentation feedback after the frame (`frame_done`); nothing is rendered when nothing changed.
- [x] Input API in physical pixels: absolute pointer, buttons, axis (v120, finger stop), keys by evdev code (`+8` for XKB), touch down/motion/up/frame/cancel; click-to-focus; keyboard focus once a toplevel maps (focus before the first configure crashes foot 1.16).
- [x] `burrow-devhost` (headless): calloop loop, simulated vsync with absolute deadlines, headless presenter doing the same per-layer damage copy as the Android swapchains (composited only for screenshots), PNG screenshots, control socket (`motion`, `button`, `axis`, `key`, `touch-*`, `resize`, `layout`, `cursor`, `layers`, `stats`, `screenshot`, `quit`).
- [ ] winit window for devhost (not needed for tests; later).
- [x] Android presenter, first cut (`burrow-android`: `ndk.rs` bindings, `presenter.rs`, `display.rs`): one child `ASurfaceControl` per layer under a root created from the `SurfaceView`'s window; per-layer damage-copy `AHardwareBuffer` swapchain (≤ 3 buffers, `CPU_WRITE_OFTEN | GPU_SAMPLED_IMAGE | COMPOSER_OVERLAY`, RGBA/RGBX, ABGR/XBGR copied as-is and ARGB/XRGB swizzled; each buffer copies `damage ∪ what it missed`, `swapchain.rs`, 5 tests); release fences from `setOnComplete` are waited on by `AHardwareBuffer_lock`; when all buffers are held the layer declines and the compositor retries (`declined_content_comes_again_next_frame`). One transaction per frame with `setDamageRegion`, position/crop/scale/z-order and `setFrameTimeline` from `AChoreographer_postVsyncCallback`; at most 2 transactions in flight. The compositor thread is an `ALooper` (Wayland fds, vsync, UI commands, completions). Surface destroyed → detach (no frames, no frame callbacks); surface created again → the layers come back from the buffers they hold.
  - [x] Frame timing (run 7): `wp_presentation_feedback.presented` carries the **present-fence signal time** (`ASurfaceTransactionStats_getPresentFenceFd` → `sync_file_info`, read without waiting; a pending fence waits on the compositor looper; no fence → the Choreographer estimate without `HwClock`). Compositor API: `frame_done` → `FrameId`, then `presented`/`discarded` (`presentation_feedback_waits_for_the_present_time`). Per-layer `setFrameRateWithChangeStrategy(…, ONLY_IF_SEAMLESS)` from content cadence (60/90/120, no vote under 45 Hz, idle layers drop their vote), capped at 60 Hz when thermal headroom ≥ 0.9. ADPF session on the compositor thread (target = vsync period, `reportActualWorkDuration2`). Every 5 s logcat `Burrow/compositor` gets `frames …, work p50/p95, copy p50/p95, MPx/s, present latency p50/p95, late, no fence, skipped` (`pacing.rs`, 4 tests).
  - **Tab S9 run 7** ([evidence](spikes/evidence/m2/tab-s9-run7.txt)): subsurfaces correct and smooth at 119.6 fps; 3 `burrow-layer-N` under `burrow`; the animation layer votes 120 Hz, the static overlay none; present fences on every frame but the first; ADPF and thermal available. Copy p50: 1.1 ms for the 820×513 animation layer; **6 ms for a full-screen 2800×1752 frame (weston-simple-shm, 54–64 fps, latency 4 vsyncs) and also 6.5–10 ms for foot frames that copy ~2 kPx** → the cost is a fixed per-write cost of the big AHB (lock/unlock), not the pixels. A presenter thread would not remove it, so it is not added; measured next with `burrow-bench ahb` and split write stats (run 8).
  - [x] Run 8 tooling: `burrow-bench ahb` (Home → *Copy bench*, or `adb shell`): copy kernels on plain memory (memcpy, byte swap, word swap; 1 and 2 threads) and `AHardwareBuffer` lock / copy / unlock per size (2800×1752, 1400×876, 820×513, 256×256), usage (presenter, `CPU_WRITE_RARELY`, no `COMPOSER_OVERLAY`) and damage (full, 64×32), JSON lines to `files/m2-ahb.jsonl`. Frame stats now split each frame's AHB writes into release-fence wait, lock, copy and unlock. The BGRA↔RGBA swap is now word-wise on `as_chunks` (NEON on arm64): desktop 2800×1752 2.65 → 1.80 ms (memcpy 1.46 ms).
  - **Tab S9 run 8** ([bench](spikes/evidence/m2/tab-s9-run8-ahb.jsonl), [log](spikes/evidence/m2/tab-s9-run8.txt)): the bench shows lock/unlock cost µs at every size and usage, copies run ~4.5 GPx/s, two threads never help. In the app the release fence never blocks (≤ 51 µs). weston-simple-shm now runs **120 fps, work 1.7 ms p50, latency 2 vsyncs** (run 7: 54–64 fps, 6.8 ms, 4 vsyncs); foot typing 1.3 ms per frame, full-screen scroll 4.2 / 6.4 ms. The run-7 6 ms writes are gone. **Decision: no presenter thread** ([ADR-0008](adr/0008-no-presenter-thread-yet.md)). Foot's typing frames present one vsync later than steady animation because the panel lowers its refresh rate when idle (platform policy; revisit with KWin in M3).
  - `setBufferTransform` is not needed while rotation is a relayout (the guest redraws at the new size); revisit with Stage B dmabuf import. (No GLES fallback presenter: ADR-0007.)
- [x] libxkbcommon 1.13.1 cross-built static for Android (`native/build-xkbcommon-android.sh`, source from the pinned snapshot, SHA-256 checked) and linked into `libburrow_host.so` (no extra `.so`). XKB data: xkeyboard-config 2.48 from the snapshot, pruned to what an RMLVO keymap needs (rules/evdev, keycodes, types, compat, symbols: 254 files, 2.8 MB) as APK assets (`native/build-xkb-data.sh`); `us` and `de` compile from exactly that set (`keyboard_layout_switch_sends_a_new_keymap` with `XKB_CONFIG_ROOT` on it).
- [x] Compositor: `set_keyboard_layout(layout, variant)` sends clients the new keymap (creates the keyboard if XKB data was missing at start); `take_cursor()` gives the host the pointer's look when it changed: hidden, a named shape, or the client's cursor surface as RGBA with its on-screen size and hotspot in physical pixels (cursor surfaces get frame callbacks; over no client the host's arrow). Tests: `cursor_surface_reaches_the_host_at_physical_size`, 3 pixel-conversion unit tests.
- [x] Test rootfs gains `foot`, `fonts-dejavu-core`, the DMZ-White cursor theme as `default`, the XKB Compose tables for en_US.UTF-8 (foot's dead keys; its Compose warning is gone), `weston-simple-shm` (taken alone from the weston `.deb`; the full weston closure is ~150 MB) and the C.UTF-8 locale (foot refuses to start without a UTF-8 locale); gconv modules and most of terminfo dropped: **9.0 MB** compressed, 33 MB unpacked. The compositor socket is `files/run/wayland-0`, `/run/wayland-0` in the guest (`WAYLAND_DISPLAY`, `XDG_RUNTIME_DIR=/run`).
- [x] App: `DisplayActivity` (full-screen `SurfaceView`, `BurrowDisplay.start/attach/resize/detach/stop`, scale = `densityDpi/160` in 1/120 steps, config changes handled without recreation) and Home buttons *weston-simple-shm* / *foot*.
- [x] `ci/compositor-sim.sh`: the device path on desktop. The test rootfs' clients run under proot exactly as the app starts them (ProotSpec → proot, Android seccomp filter, ART signal mask) and connect to `burrow-devhost` through the bound `/run`: **PASS** (weston-simple-shm 61 frames/s; foot receives evdev keys a b y ⏎ as `abz` after `layout de`; foot's theme cursor reaches the host as a 32×32 image with hotspot 15,15 at scale 1.5). `ci/proot-hello-sim.sh` still PASS on the new rootfs.
- [x] Android input → compositor (input APK, run 6): a lock-free SPSC ring of 32-byte records in a direct `ByteBuffer` (Kotlin `InputRing` producer, release fence + `tail`; Rust `input.rs` consumer on the compositor thread), one `inputReady` JNI wake per Android input batch, not per event (§6.6 Threading). Golden records tested on both sides (`InputRingTest`, `input.rs` 4 tests).
  - Keyboard: scan code = evdev code; Android's auto-repeat swallowed (clients repeat from `repeat_info`, taken from `ViewConfiguration`); volume/power/home/app-switch and keys without a scan code stay with Android. Layout detected per keyboard from its `KeyCharacterMap` (us, de, ch, fr, be, gb, es, it, pt, se, no, dk; `KeyboardTest`) and switched synchronously before its first key; re-detected when the device changes (layout picked in Settings). XKB data installed from the APK assets into `files/xkb` once per version (`XkbDataTest`), `XKB_CONFIG_ROOT`.
  - Mouse and physical touchpad: absolute motion, buttons from the button-state diff (left/right/middle/back/forward), wheel at 15 logical px + v120 per notch, the touchpad's two-finger swipe as finger scroll with stop (`PointerTest`).
  - Cursor: the compositor's cursor (client surface → RGBA, or a name) goes to the UI thread through an eventfd on the main looper and `takeCursor`; images become `PointerIcon.create` (scaled to physical size, cached by content), names map to system types, hidden = `TYPE_NULL`.
  - Touch modes (Home chips; default Tablet on ≥ 600 dp, else Touchpad): Direct (`wl_touch`, ids = Android pointer ids, frames), Tablet (pointer at the finger, tap = click, drag past touch slop, long-press = right click, two-finger scroll), Touchpad (relative cursor drawn by the host on a `burrow-cursor` SurfaceControl above all layers, moved in its own transaction per batch; tap, tap-and-drag, two-finger tap = right click, two-finger scroll) (`TouchTest`, 9).
  - Not yet: `zwp_relative_pointer_v1`/`zwp_pointer_constraints_v1` (pointer capture), `zwp_pointer_gestures_v1`, `wp_cursor_shape_v1`, pinch in Touchpad mode, stylus as `zwp_tablet_v2`, system-shortcut capture (SPIKE-9).

**Desktop numbers (devhost release, x86_64 4 vCPU, weston-simple-shm full-screen redraw every frame):** 1280×800: 60 fps, 13 % of one core for the damage copy with format conversion; 2560×1600: 40 fps (client-bound), 32 % of one core. Baseline for the Android presenter; the copy there is a plain memcpy into the AHB (no conversion for ABGR/XBGR).

**Tab S9 run 4** ([evidence](spikes/evidence/m2/tab-s9-run4.txt)): after reinstalling the test image, weston-simple-shm runs full screen and very smooth; foot shows its prompt at scale 1.708 on the 2800×1752 120 Hz panel; rotation and Home → back work. The crash when going back from the display to Home was the `proot-output` reader thread: killing proot closes its pipe and the resulting `IOException` was uncaught. Fixed in `ProotRuntime.runHost` (regression test `ProotRuntimeTest.cancellationWhileOutputIsStreamingThrowsNothingOnTheReader`); **confirmed on the Tab S9 with run 5** (back to Home: no crash, the log ends with `wayland foot: stopped`). `dumpsys SurfaceFlinger` confirms the layer tree: `SurfaceView(BLAST)` → `burrow` (root) → `burrow-layer-1` (foot), RGBA_8888, an HWC output layer. Since then: a missing client says "reinstall the test image", and a looper wake race at stop is fixed (e40d51e).

**Tab S9 run 6** ([evidence](spikes/evidence/m2/tab-s9-run6.txt)): keyboard with the German layout (`yz äöü ß`, AltGr+Q = `@`, dead key `^` `e` = `ê`), mouse and touchpad with the client's cursors as `PointerIcon` (shape changes follow foot), and all three touch modes work.

**Acceptance (SPEC §11)**
- [ ] ⧗ On both devices, `foot` and `weston-simple-shm` from the test rootfs render and take keyboard, mouse and touch input. **Tab S9: done (runs 4 and 6).** Pixel 9: pending.
- [x] On devhost, protocol unit tests and a headless screenshot test with `foot` pass: `burrow-compositor/tests/protocol.rs` (10: Appendix A globals, fullscreen configure in logical units + preferred scale 180 at 1.5, resize reconfigure, damage-only updates + frame callbacks + buffer release, subsurface layers in stacking order incl. `place_below`, fractional scale 1:1, pointer enter in surface coordinates + keys) and `burrow-devhost/tests/clients.rs` (3: `weston-simple-shm` renders and animates, `weston-subsurfaces` gives 3 layers, `foot` receives typed `abc⏎` and relayouts 1280×800 → 800×1280 at scale 1.5). CI installs weston and foot so these run there.
- [ ] ⧗ Rotation and freeform resize relayout `foot` (devhost: done in `clients.rs`; **Tab S9: done** (rotation run 4, freeform resize in split/pop-up view confirmed by the owner 2026-12-16); Pixel 9: pending).
- [ ] ⧗ `weston-subsurfaces` renders correctly, and each subsurface is its own `ASurfaceControl` (devhost: 3 layers; **Tab S9: done, run 7**: `burrow` → `burrow-layer-17/18/19`, smooth at 120 fps; Pixel 9: pending). weston-subsurfaces needs Mesa, which the test image does not carry, so the device check uses **`burrow-subsurfaces`** (`rust/burrow-testclients`): a fullscreen shm toplevel with an animated desync subsurface and a translucent overlay, all at physical resolution through fractional scale + viewporter, like KWin's overlay layers. Tests: `burrow-testclients/tests/subsurfaces.rs` (3 layers at 1.5×: 1500×900 background, 720×450 animation at 60,60, translucent overlay; only the animation is damaged) and `ci/compositor-sim.sh` step 4 under proot + Android filter: **PASS** (3 layers, 62 updates/s at the devhost 60 Hz vsync).

## M3: Plasma on proot (in progress, started 2026-12-16)
Owner's choices: KWin **6.7.4 first** (stock, from the snapshot), then 6.8 with the ADR-0005 patch; full arm64 images built on **GitHub Actions arm64** runners; dev images reach the phone by **debug sideload** ("Install image from file" in debug builds only, SHA-256 checked); default apps (O4): **Konsole, Dolphin, Kate, System Settings** only (SPEC §13).

**Scope (SPEC §11 M3)**
- [x] Host globals KWin's nested backend requires: `wp_single_pixel_buffer_manager_v1` (a single-pixel buffer is a solid colour layer, `ASurfaceTransaction_setColor` on Android), `zwp_pointer_constraints_v1`, `zwp_relative_pointer_manager_v1` (fb8b76f; `single_pixel_buffer_is_a_solid_layer_under_the_subsurface`).
- [x] `burrow-proto` (§6.9: postcard, u32-LE length frames, append-only enums; golden bytes test) and `burrow-agent` (Hello, Ping/Pong, `SessionReady` when `org.kde.plasmashell` is on the bus, `RequestStop` → logout, `SessionExited`; `tests/lifecycle.rs`); devhost `--agent`, control commands `agent`, `agent-stop` (e2c6fe0).
- [x] `burrow-guest` `.deb` (`rootfs/debian/build-guest-deb.sh`: agent, `session-start`, `/etc/xdg` defaults: low-latency KWin, no blur, no screen lock, no Baloo, no KWallet). `session-start` creates the sticky `/tmp/.X11-unix` and `/tmp/.ICE-unix` (without them Xwayland's sockets fail and the session stalls before plasmashell). `rootfs/build.sh --deb FILE` installs local packages into the image.
- [x] `ci/devhost-plasma-test.sh` + `.github/workflows/integration.yml` (§10.2 steps 1–4, x86_64; the image is cached by its inputs, burrow-guest of the checkout is layered on top).
- [x] Full arm64 image on Actions: `rootfs.yml` builds natively on `ubuntu-24.04-arm`. Branch pushes that touch `rootfs/`, burrow-agent or burrow-proto produce an unsigned full image with burrow-guest as the 7-day artifact `rootfs-full-arm64` (tarball, `manifest.json`, `SHA256SUMS`). Tags and manual publishing runs sign and publish as before. **First run green** ([run 49817390131](https://github.com/Pinguin2001/win-app-android/actions/runs/49817390131), 7 min): `rootfs-20261215-full-arm64.tar.zst` 530 MB compressed, 2.3 GB unpacked, 961 packages, SHA-256 `746b5ffd…dd404`, 0 packages with ELF below 16 KB alignment.
- [x] Debug builds: Home → *Install image from file* ([ADR-0009](adr/0009-debug-image-sideload.md)). It takes the artifact zip, checked against its `SHA256SUMS` / `manifest.json`, or a bare `.tar.zst` (hash logged), and installs it as `dev-<sha>` through the normal extractor in the foreground service. Never in release builds. `SideloadImageTest` (8).
- [x] Fake `/proc` writer (`burrow-runtime::fakeproc`): `stat`, `loadavg`, `uptime`, `version`, `vmstat`. CPU counters come from the app's own processes (same uid), and the files are refreshed every 2 s by a thread. 6 tests.
- [x] `ci/plasma-proot-sim.sh`: the M3 device path on desktop. The full amd64 image runs Plasma under proot with the Android filter, as uid 1000, with fake `/proc`, against devhost: **PASS** ([log](spikes/evidence/m3/plasma-proot-sim.txt), [Kickoff](spikes/evidence/m3/proot-sim-launcher.jpg)). SessionReady comes 4.0 s after proot start and the panel at 8.5 s; the launcher opens and logout is clean. Found and fixed on the way: proot had no translation for `creat(2)` after SIGSYS (x86_64 only), so ksmserver could not lock `~/.ICEauthority` (`patches/proot/0005`). `session-start` compiles the session's locale on first use (+1.5 s once).
- [x] App: Home → *Plasma (M3)*: shell chips (Desktop by default, Mobile, Automatic; onboarding asks the same) and **Start desktop**. The display starts the compositor on `files/run/user/1000/burrow-0`, then the foreground service runs `session-start <shell>` under proot as uid 1000 (Appendix D environment: Android locale and time zone, `LP_NUM_THREADS` = big + mid cores) with fake `/proc` and the agent socket. `/etc/resolv.conf` follows the active network (`DnsWriter`). Logs show the cold-start phases (agent connected, SessionReady). *Stop* asks the agent to log out, kills the session after 10 s, then stops the compositor (Back logged out too until run 10; now it leaves the session running, see below). `DesktopSessionTest` (5); native `session.rs` (2) and `AgentLink::close` (1).
- [x] Owner's report after run 4: the desktop works on the Tab S9 and the Pixel 9, desktop and mobile shell. Two image bugs fixed:
  - **sudo** failed ("/etc/sudo.conf is owned by uid 1000"). Fix ([ADR-0011](adr/0011-keep-setuid-bits-for-sudo.md)): the installer records the image's setuid files in `setid.list`, and proot makes an exec of a listed file pretend root (`patches/proot/0006`). Run 5 showed that keeping the bits alone does not work on Android: `/usr/bin/sudo` was `0555` on the Tab S9. Tests: `install_writes_the_setid_list_beside_the_rootfs`, `setid_list_beside_the_rootfs_goes_to_proot`; the sim strips the bits like Android and still passes its sudo step, and fails with the device's message when the list is removed. `extracts_files_links_and_modes`; `ci/plasma-proot-sim.sh` step "sudo": **PASS**. As an unprivileged host uid under the Android filter: `sudo id`, `sudo -u user id`, `sudo apt-get update` + install, no warnings.
  - **Keyboard was en_US in Plasma.** Nested KWin applies its own keymap. The app now passes the attached keyboard's layout, and `session-start` writes it to `kxkbrc` (only when it changed: kwriteconfig6 is slow under proot). `keyboardLayoutGoesToTheGuestOnlyWhenValid`; sim step "keyboard" (`LayoutList=de`): **PASS**. Typing ä on the device is still to check (run 5).
  - Sim after both: SessionReady 4.5 s, panel 9.9 s (warm, on a different VM than the 3.6 s / 8.3 s above, so not comparable; the steady-state addition is three `grep`s).
- [x] Device findings of runs 4–9 (sudo, CI setuid bits, keyboard layout, Firefox's seccomp sandbox) written up in [M3 device findings](spikes/M3-device-findings.md). **Run 7: sudo works; run 9: Firefox works with its content sandbox on** ([screenshot](spikes/evidence/m3/tab-s9-run9-firefox-sandbox-on.jpg); proot `0007`, `0008`, [ADR-0012](adr/0012-guest-seccomp-traps-go-to-the-guest.md)).
- [x] Mobile shell on a device: the owner's report after run 4 (above) covers both shells on both devices.
- [x] **Session outlives the display (SPEC §6.13, owner's choice "keep running, freeze after 5 min").** Back, Home or switching apps leave Plasma running with its notification; *Open desktop* (Home) or *Open* (notification) reattaches the same compositor at the current size. After 5 min hidden the guest is frozen; it thaws on return and before Stop logs out. Parts:
  - `burrow-runtime::freeze` (stop proot, then `tgkill` SIGSTOP to every guest thread; thaw guests first, then proot, re-CONT stragglers), JNI `BurrowSession.freeze/thaw/guestProcessCount`; 5 Rust tests incl. a busy multithreaded process tree.
  - `ci/plasma-proot-sim.sh` step "freeze": **PASS**, "19 guest processes stopped, 0 CPU ticks in 3 s; thaw: 19 running again, the launcher toggles" (the first version, a process-directed SIGSTOP, left KWin's threads running under ptrace).
  - `SessionFreezer` (reconciler: freeze when running, hidden and the delay expired; `SessionFreezerTest` 6), `DesktopHost` (the compositor and its input ring live per process, stopped when the session ends), `DisplayActivity` reattach, `ChildProcesses` (proot's pid from `/proc`, as `Process.pid()` needs API 37.2; `ChildProcessesTest` 3).
  - Device check: **Tab S9 run 10 works** (reattach, freeze after 5 min, thaw, Stop); Pixel 9 pending.
- [x] Process count on the device: 17 guest processes at SessionReady, 15 at the freeze (Tab S9 run 10), under the 32 limit with the image's trims.
- [ ] ⧗ **Phantom-process gate** ([ADR-0013](adr/0013-desktop-requires-the-phantom-process-limit-off.md), owner's choice: "disable starting the container if the setting isn't set correctly", replacing kill detection). *Start desktop* stays disabled while `settings_enable_monitor_phantom_procs` is not `false`; Home shows the fix-it card (Developer options route, adb command, Re-check) and follows the setting live. `runDesktop` and `DisplayActivity` refuse too. `PhantomLimitTest` (2). Device check: run 11.
- [ ] Still open: KWin first-frame phase in the cold-start split.
- [ ] ◐ Plasma 6.8 + patched KWin `.debs` (overlays) ([ADR-0010](adr/0010-plasma-6.8-from-experimental.md)). **Owner's choice after run 3: skip the stock-6.7.4 device milestone.** Stock KWin 6.7.4 cannot run under Android's app SELinux policy (null udev monitor in `GpuManager`). Patch `0001` already tolerates that. Done so far:
  - `rootfs/apt/pin-plasma-6.8.sh`: experimental's 6.8.x binaries (119 for the desktop set) pinned over testing; Qt 6.11.2 and Frameworks 6.32 stay at testing (apt simulation in a testing container).
  - `rootfs/debian/build-kwin-deb.sh`: Debian's `kwin 4:6.8.4-1` + `patches/kwin` as `4:6.8.4-1+burrow1`; both patches apply to Debian's source.
  - `rootfs/build.sh` full profile: experimental + pin, `--deb` files installed in one `dpkg -i`.
  - `sigsys-sim` refuses the uevent netlink socket with EACCES, like Android. `ci/sigsys-sim.sh`: PASS.
  - amd64 KWin packages built locally (24 min, 4 packages, marker included). Full amd64 image with Plasma 6.8: 558 MB compressed, 975 packages. It needed `libgles2`: KWin's GL path dlopens `libGLESv2.so.2`, which the 6.7.4 QPainter image never loaded.
  - **devhost-plasma-test on 6.8: PASS** ([log](spikes/evidence/m3/devhost-plasma68-test.txt), [desktop](spikes/evidence/m3/plasma68-devhost-desktop.jpg)): SessionReady 1.3 s, panel, Kickoff, logout.
  - **plasma-proot-sim on 6.8 with the uevent socket refused: PASS** ([log](spikes/evidence/m3/plasma68-proot-sim.txt), [Kickoff](spikes/evidence/m3/plasma68-proot-sim-launcher.jpg)): SessionReady 3.6 s and panel 8.3 s warm (6.7.4: 4.0 s / 8.5 s). With no uevent socket, only KWin (patched: "No udev monitor, GPU hotplug is disabled") and Solid's UdevQt ("unable to create udev monitor connection", handled) noticed. Nothing else in the session crashed.
  - Found and fixed on the way: clicks on the panel went to the desktop. KWin's patched panel sits on an overlay subsurface. Crossing onto it gives only `wl_pointer.enter`, and KWin's nested backend takes positions only from `motion`. The host now sends a motion after each enter, and it re-picks the focus before a button or scroll when the surface under a still pointer changed (`entering_a_subsurface_sends_motion_and_a_click_after_it_unmaps_reaches_the_parent`).
  - **CI green on 6.8:**
    - `integration` [run 49871368537](https://github.com/Pinguin2001/win-app-android/actions/runs/49871368537): amd64 KWin built in the job, image 555 MB / 976 packages; SessionReady 1.0 s, panel, launcher, logout.
    - `rootfs` [run 49871413641](https://github.com/Pinguin2001/win-app-android/actions/runs/49871413641): arm64 KWin built natively, `rootfs-20261215-full-arm64.tar.zst` 530 MB / 969 packages, SHA-256 `3c082c56…a0ca8ec8`, 2786 ELF files, none below 16 KB alignment. Artifact `rootfs-full-arm64` until 2026-12-23.
    - The KWin packages are cached by their inputs. The arm64 cache is saved right after the build.
  - Open: device run 4 (below).

**Acceptance (SPEC §11)**
- [x] §10.2 steps 1–4 pass in CI. **Local: PASS** ([log](spikes/evidence/m3/devhost-plasma-test.txt), [panel](spikes/evidence/m3/devhost-desktop.jpg), [Kickoff open](spikes/evidence/m3/devhost-launcher.jpg)): SessionReady 1.0 s after start, panel border detected, a click on the launcher opens Kickoff, logout gives `SessionExited 0`. **CI: PASS** (`integration` [run 49815775046](https://github.com/Pinguin2001/win-app-android/actions/runs/49815775046) and on d183b44, SessionReady 1.0 s; the image builds in the job when its cache is cold).
- [ ] ⧗ On both devices, the panel appears (cold-start time with the `burrow-bench` phase split). **Tab S9 run 1: no panel**: kwin_wayland dies ~0.4 s after start ([log](spikes/evidence/m3/tab-s9-run1.txt)). Run 2: `kwin_wayland` dies of SIGSEGV during Qt application setup ([log](spikes/evidence/m3/tab-s9-run2.txt)); Run 3 ([log](spikes/evidence/m3/tab-s9-run3.txt)): `pc` in `KWin::UdevMonitor::fd()` called from `GpuManager::GpuManager()` with a null monitor; Android denies apps the uevent netlink socket. Fixed by our KWin 6.8 (ADR-0010).
- [ ] ⧗ Konsole, Dolphin, System Settings and an Xwayland app work.
- [ ] ⧗ A scrolling Konsole goes onto an overlay layer; KWin steady CPU with overlays on and off.
- [x] `apt install` of a new package works. **Tab S9 run 7:** `sudo apt install sl firefox-esr` installed both from the snapshot mirror, and Firefox ran (run 9). Pixel 9: not checked separately (same image and proot).
- [ ] ⧗ Stop, restart and app-kill recovery work.

## M5: Zero-copy GPU on Adreno (Tab S9) (started 2026-12-17, before M4: [ADR-0014](adr/0014-gpu-on-adreno-before-input-ux.md))
Owner's choices: **GPU now, M4 after**; **G1 first, then G2**.

**Scope (SPEC §11 M5)**
- [ ] ◐ Burrow Mesa build (Turnip KGSL + Zink): `rootfs/debian/build-mesa-deb.sh`, Debian's Mesa 26.2.8-2 with `-Dfreedreno-kmds=msm,kgsl` → `+burrow1`. It is in the arm64 full image (`rootfs.yml`, cached). **CI green:** `rootfs` [run 50071289052](https://github.com/Pinguin2001/win-app-android/actions/runs/50071289052): arm64 Mesa built natively (the build checks that Turnip has the KGSL backend). Image `rootfs-20261215-full-arm64.tar.zst`: 538 MB compressed, 974 packages, SHA-256 `44f9e6bc…279ad1`, no ELF below 16 KB alignment. Artifact `rootfs-full-arm64` until 2026-12-24. Locally (amd64): the six `.debs` install over Debian's with apt consistent, and llvmpipe and Zink (on lavapipe) render. Burrow's own apt repository is still to do.
- [x] G1 for Adreno. **Tab S9 run 12 works** ([log](spikes/evidence/m5/tab-s9-run12.txt), [glmark2](spikes/evidence/m5/tab-s9-run12-glmark2.jpg)). `burrow-session: graphics G1: zink Vulkan 1.4(Turnip Adreno (TM) 740 (MESA_TURNIP))`, and Plasma came up on it: SessionReady at +8.8 s, including the one-time check (0.95 s) and a locale compile. `glmark2-es2-wayland` 800×600 runs on Zink/Turnip: **score 400**. Frame times are nearly flat across scenes (2.0–2.7 ms; terrain 7.1 ms), so a fixed per-frame cost (CPU readback through the shm WSI, the shm commit under proot) bounds it, not the GPU. This is the copy G2 removes. `vulkaninfo` lists only llvmpipe: Turnip's KGSL backend refuses instances that enable `VK_KHR_display`, and vulkaninfo enables every instance extension ([screenshot](spikes/evidence/m5/tab-s9-run12-vulkaninfo-khr-display.jpg)). Zink and ordinary Vulkan apps are not affected. Still to report: how the desktop feels, Firefox `about:support`, `vkcube`. The app asks for G1 when the probe finds Adreno with KGSL (`BackendSelector`, `GpuTier`, Home → Graphics; `GpuTierTest` 2, `BackendSelectorTest`). `session-start` checks Zink on Turnip (cached) and falls back to S with a reason. `ci/plasma-proot-sim.sh` asks for G1 and checks the fallback. Device check: run 12.
- [ ] ◐ G2 per SPIKE-8 (host-allocated AHBs, KWin on the GPU, direct `setBuffer`). Owner: **KWin's output first**. Step 2 spike (a host AHB rendered into by the guest): `burrow-bench ahb-share` + `burrow-gpu-probe` (`burrow-proto::hwbuffer` tests, `fdpass` tests). Desktop round trip works with llvmpipe (16/16 pattern, drawing reaches the host); Zink on lavapipe has no dmabuf import, so Turnip's answer needs the device: run 13 ([SPIKE-8](spikes/SPIKE-8-zero-copy-adreno.md)).
- [ ] Tier microbenchmark and auto-selection.

**Acceptance (SPEC §11)**
- [ ] On the Tab S9, G2 meets the §7 G2 gate and the Tab S9 budget column.
- [ ] ◐ `glmark2-es2-wayland` and `vkcube` run, with results recorded. glmark2 on G1: 400 (Tab S9 run 12); vkcube and the G2 numbers to follow.
- [ ] A 30-minute soak shows no corruption.

## M4–M11
See SPEC §11. Add each milestone's acceptance criteria here as checklist items when the milestone starts.

## Needs device check
_(Manual steps for a human to run on hardware, with expected results.)_

### M5 run 13: can Turnip render into a host buffer? (Tab S9; SPIKE-8 Stage B step 2)
Needs the `rootfs-full-arm64` artifact of `rootfs` [run 50256657794](https://github.com/Pinguin2001/win-app-android/actions/runs/50256657794) (adds `/usr/lib/burrow/burrow-gpu-probe`; tarball SHA-256 `6d0f8edf…2427da`, zip `a643a941…5ed485`, until 2026-12-25) and `build/apk/burrow-m5-run13-debug.apk`.
1. Install both. No desktop session needed (stop it first if one runs).
2. Home → **GPU buffer test**. It runs twice (Zink, then llvmpipe), a few seconds each.
3. Share the Logs from `gpu share:` to the end. Key lines: `ahb-share: AHB …` (the buffer's layout), `burrow-gpu-probe: EGL … dma_buf_import …`, `imported …`, `pattern N of 16 match`, and the two JSON lines (`"ok":true` is the goal, for Zink above all). The same JSON is in `Android/data/dev.burrow.desktop/files/m5-gpu-share.jsonl`.

### M5 run 12: G1, the desktop on the Adreno GPU (Tab S9)
**Result** (owner, 2026-12-18): **G1 works**: Zink on Turnip at session start, Plasma up, glmark2 score 400 on the Adreno 740. `vulkaninfo` only shows llvmpipe (Turnip/KGSL refuses `VK_KHR_display`, which vulkaninfo enables). [Log](spikes/evidence/m5/tab-s9-run12.txt).
Needs a new image: the `rootfs-full-arm64` artifact of `rootfs` [run 50071289052](https://github.com/Pinguin2001/win-app-android/actions/runs/50071289052) (Burrow's Mesa, mesa-utils, vulkan-tools, glmark2; zip SHA-256 `9d7e9020…2fb0c04`), installed with *Install image from file*, and `build/apk/burrow-m5-run12-debug.apk`.
1. Report screen: expect `Graphics tier: G1 (Adreno through KGSL: …)`. Home → Graphics: leave it on *Automatic*.
2. Start the desktop. In the Logs, find `desktop: graphics G1 asked` and the guest's line `burrow-session: graphics G1: zink Vulkan … (Turnip Adreno (TM) 740 …)`, or `graphics S (G1 not available: <reason>)`. Share the line either way.
3. If G1 is used: does the desktop look right (panel, Kickoff, windows, no corruption), and does it feel faster or slower than before? In Konsole: `vulkaninfo --summary` (expect "Turnip Adreno (TM) 740"), `eglinfo -B | grep -i renderer`, then `glmark2-es2-wayland` (share the score) and `vkcube-wayland` (or `vkcube --wsi wayland`). Firefox: does `about:support` show WebRender on the GPU (Compositing: WebRender)?
4. If KWin crashes or the screen is wrong: Home → Graphics → *Software*, start again (back to Tier S), and send the session log.

### M3 run 11: the desktop needs the phantom-process limit off (Tab S9, Pixel 9)
1. Install `build/apk/burrow-m3-run11-debug.apk`. If the limit is already off, turn it back on first: `adb shell settings put global settings_enable_monitor_phantom_procs true` (or delete it: `adb shell settings delete global settings_enable_monitor_phantom_procs`).
2. Open Home. Expected: *Start desktop* and *Diagnose KWin* are greyed out, and the fix-it card shows the adb command with Copy and Re-check.
3. With Home open, run `adb shell settings put global settings_enable_monitor_phantom_procs false` (or toggle Developer options → *Disable child process restrictions* and come back). Expected: the card goes away at once (or on return), and the line "the desktop can start" shows; *Start desktop* is enabled.
4. Start the desktop. Expected: the Logs show `desktop: phantom-process limit off`, and Plasma comes up as before.
5. Turn the limit back on while the desktop runs. Expected: the running session is not touched; after Stop, *Start desktop* is greyed out again.

### M3 run 10: the desktop keeps running in the background (Tab S9, Pixel 9)
**Result** (owner, 2026-12-17, Tab S9): **works.** Back → `desktop: hidden`, Open desktop → `desktop: reattached at 2800x1752` (no new login; `top` kept running), `desktop: frozen after 5.0 min hidden (15 guest processes stopped)`, `desktop: thawed, the desktop is visible again (15 guest processes continued)` 5 min later, then Stop → logout, `SessionExited 0`, compositor stopped. SessionReady at +5.5 s; **17 guest processes at SessionReady** (Android's phantom limit is 32 across all apps). Pixel 9 not reported yet. ([log excerpt](spikes/evidence/m3/tab-s9-run10.txt))
1. Install `build/apk/burrow-m3-run10-debug.apk` (same image). Start the desktop, open Konsole and run `top`.
2. Press Back. Expected: Home shows **Open desktop** instead of Start desktop; the notification stays; Logs show `desktop: hidden; … freezes after 5.0 min`.
3. Tap **Open desktop**. Expected: the same desktop comes back at once (no new login, `top` still running), Logs show `desktop: reattached at …`.
4. Press Home, wait 6 min, then tap the notification's **Open**. Expected: Logs show `desktop: frozen after 5.0 min hidden (N guest processes stopped)` while away and `desktop: thawed, … (N …)` on return; `top`'s clock jumped and runs again; mouse, keyboard and the panel work.
5. Rotate or resize in DeX while the desktop is open, and once while it is hidden. Expected: the desktop follows the new size after returning.
6. Leave it hidden for a while, then **Stop** from the notification. Expected: logout (thawed first), the notification goes away, Home shows Start desktop again. Also try Stop from Home while the desktop is open: its window closes.
7. Share the Logs, including `desktop: N guest processes at SessionReady` (for the process-count trim item).

### M3 run 9: Firefox tabs with the sandbox on (Tab S9, Pixel 9)
**Result** (owner, 2026-12-17): **works.** Firefox ESR 153.8 loads mozilla.org with its content sandbox on; no `exited on signal` lines ([screenshot](spikes/evidence/m3/tab-s9-run9-firefox-sandbox-on.jpg)).
**Run 8 result** (owner): with `MOZ_DISABLE_CONTENT_SANDBOX=1` Firefox works; with the sandbox, content processes `exited on signal 31`. Cause: each new thread's `set_robust_list` (trapped by Android, with all signals blocked) makes the kernel reset Firefox's SIGSYS handler; reproduced on desktop with `tests/sigsys/guest-filter.c`. Fixed in proot (`patches/proot/0008`, [ADR-0012](adr/0012-guest-seccomp-traps-go-to-the-guest.md), owner's choice over turning the sandbox off).
1. Install `build/apk/burrow-m3-run9-debug.apk` (same image).
2. Start the desktop, run `firefox-esr` from Konsole (without the variable) and load a few sites.
3. Expected: no `exited on signal` lines, tabs load. Share any `exited on signal N` lines and the session log if not.

### M3 run 8: Firefox tabs (Tab S9, Pixel 9)
**Run 7 result** (owner): **sudo works** with the rebuilt image (`sudo apt install sl firefox-esr` succeeded). Firefox's tabs crashed in a loop ("Gah. Your tab just crashed"; content processes `exited on signal 11`). Cause: proot handled the SIGSYS of Firefox's own seccomp sandbox as if Android had trapped the syscall ([ADR-0012](adr/0012-guest-seccomp-traps-go-to-the-guest.md), `patches/proot/0007`).
1. Install `build/apk/burrow-m3-run8-debug.apk` (keep the run 7 image; no reinstall needed).
2. Start the desktop, open Firefox and load a few sites (e.g. wikipedia.org, a video site).
3. Expected: tabs load and do not crash. If a tab crashes, start Firefox from Konsole and share the `exited on signal N` lines (N tells which case it is: 31 = the nested SIGSYS case in ADR-0012).
4. As a check of the old behaviour's cause, `MOZ_DISABLE_CONTENT_SANDBOX=1 firefox-esr` should work in both runs.

### M3 run 7: sudo with a rebuilt image (Tab S9, Pixel 9)
**Run 6 result** (owner): same sudo error. The install log showed `"setidFiles":0`: the CI image had no setuid files, because the non-root build's `--chown-to-caller` step cleared the bits (reproduced locally as a non-root caller; fixed, and `rootfs/build.sh` now fails if sudo has no setuid bit). The run 6 APK is unchanged.
1. Download the `rootfs-full-arm64` artifact of [rootfs run 50023241474](https://github.com/Pinguin2001/win-app-android/actions/runs/50023241474) (SHA-256 of the tarball `890eb007…69c7ddd8`, until 2026-12-24). Checked: the tarball has 12 setuid/setgid files, `/usr/bin/sudo` is `-rwsr-xr-x`.
2. Keep the run 6 APK. Home → **Install image from file** with the new zip. Expected in the install log: `"setidFiles":` about 12, `"setidDropped":` any value.
3. In Konsole: `sudo id` (expected `uid=0(root)`), `sudo apt update`, `sudo apt install -y sl`.
4. Share the install log line and any unexpected `sudo:` output.

### M3 run 6: sudo from the image's setid list (Tab S9, Pixel 9)
**Run 5 result** (owner): the German layout works. sudo still failed: `/usr/bin/sudo` was `-r-xr-xr-x` (Android dropped the setuid bit).
1. Install `build/apk/burrow-m3-run6-debug.apk`.
2. Home → **Install image from file** with the same run 5 zip (rootfs run 50015322947). The reinstall writes `setid.list`; the image itself is unchanged. The install log line shows `"setidFiles"` and `"setidDropped"`.
3. Start the desktop. In Konsole: `sudo id` (expected `uid=0(root)`), `sudo apt update`, `sudo apt install -y sl`.
4. Share the install log line and any unexpected `sudo:` output.

### M3 run 5: sudo and the German layout (Tab S9, Pixel 9)
**Run 4 result** (owner): Plasma 6.8 works on both devices, desktop and mobile shell; `sudo` failed and the layout was en_US.
1. Download the `rootfs-full-arm64` artifact of [rootfs run 50015322947](https://github.com/Pinguin2001/win-app-android/actions/runs/50015322947) (SHA-256 of the tarball `19f819b9…410ef9`, until 2026-12-24). It has the new `session-start`.
2. Install `build/apk/burrow-m3-run5-debug.apk`, then Home → **Install image from file** with the new zip. A reinstall is required: images extracted before run 5 have no setuid bits.
3. Connect the keyboard *before* **Start desktop** (the layout is read at session start). Expected in the log: `desktop: … keyboard de, …`.
4. In Konsole: type `äöüß` and `@` (AltGr+Q). Then `sudo id` (expected: `uid=0(root)`, no warnings) and `sudo apt update`.
5. Share the log lines from step 3 and any `sudo:` output that is not the expected result.

### M3 run 4: Plasma 6.8 with Burrow's KWin (Tab S9)
**Run 3 result** ([log](spikes/evidence/m3/tab-s9-run3.txt)): stock KWin 6.7.4 dereferences a null udev monitor, because Android denies apps the uevent netlink socket. The owner chose to move to Plasma 6.8 with our patched KWin ([ADR-0010](adr/0010-plasma-6.8-from-experimental.md)). Both desktop sims pass with that socket refused.
1. Download the `rootfs-full-arm64` artifact of [rootfs run 49871413641](https://github.com/Pinguin2001/win-app-android/actions/runs/49871413641) (zip, ~530 MB; SHA-256 of the tarball `3c082c56…a0ca8ec8`).
2. Install `build/apk/burrow-m3-run4-debug.apk` over run 3. It carries a host compositor fix: clicks on KWin's overlay panel used to land on the desktop.
3. Home → **Install image from file** → pick the zip; wait for "installed dev-…".
4. Home → **Diagnose KWin** (expected: `kwin_wayland still running after 10 s (good)`), then Back.
5. Home → Plasma (M3): **Desktop**, **Start desktop**. Expected: wallpaper, then the panel, within ~10–20 s.
6. With the mouse, click the launcher (bottom left) and open Konsole, Dolphin and System Settings. Type in Konsole (German layout).
7. Back (logout), then share the logs. Wanted: the cold-start lines (agent connected, SessionReady), any `burrow-sigsys:` lines other than `set_robust_list`, and screenshots of the desktop and Kickoff.

### M3 run 3: KWin crash backtrace (Tab S9)
**Run 2 result** ([log](spikes/evidence/m3/tab-s9-run2.txt)): `kwin_wayland` dies of **SIGSEGV** ~0.5 s after start. That happens during Qt application setup, after the QPA plugin loaded and before KWin's crash handler exists. It is not a phantom-process kill (none in logcat) and not a SIGSYS trap.
1. Install `build/apk/burrow-m3-run3-debug.apk` over run 2 (the image stays).
2. Home → **Diagnose KWin**; wait ~10 s; Back.
3. Share logs. Wanted: `diag: crash reporter preloaded` and every `burrow-segv:` line (signal, fault address, `pc`/`lr` as `library+offset`, backtrace).

### M3 run 2: KWin diagnosis (Tab S9)
**Run 1 result** ([log](spikes/evidence/m3/tab-s9-run1.txt)): the image installed fine (10 s), and the agent connected 1.3 s after start. But kwin_wayland died ~0.4 s after each start: 11 starts in 4 s, then the session logged out cleanly, with no panel. It dies before KWin's crash handler is installed, so the log has no reason.
1. Install `build/apk/burrow-m3-run2-debug.apk` over run 1 (the image stays).
2. Home → **Diagnose KWin**. This runs `kwin_wayland` alone for 10 s against the host compositor. Then press Back.
3. Share logs. Wanted: the `diag:` lines (the exit status, which names the signal if KWin was killed), `desktop: phantom-process monitor …`, and any `burrow-sigsys:` lines.
4. Right after, `adb logcat -d | grep -iE "phantom|avc.*untrusted_app|Killing"` on the Tab S9 (`adb devices -l` should list it).

### M3 run 1: Plasma Desktop on the Tab S9 (proot)
1. **Phantom-process limit off** (Plasma runs ~30 processes; Android kills "phantom" children beyond 32): `adb shell settings put global settings_enable_monitor_phantom_procs false`, or Developer options → *Disable child process restrictions*.
2. **Image:** on the branch's newest green `rootfs` run (Actions → rootfs → `claude/wizardly-bohr-xa7o65`), download the artifact **`rootfs-full-arm64`** (a ~530 MB zip) and copy it to the tablet as it is (don't unzip).
3. Install `build/apk/burrow-m3-run1-debug.apk` (debug build). Home → **Install image from file** → pick the zip. Expected in Logs: `copied … MiB` lines, then `image rootfs-…-full-arm64.tar.zst: SHA-256 … matches its SHA256SUMS`, then `installed dev-… in … ms`. Extraction takes a few minutes (2.3 GB).
4. Home → Plasma: **Desktop** (default) → **Start desktop**. Expected:
   - Logs: `desktop: desktop shell, LANG=…`, `agent 0.1.0 connected at +… ms`, `SessionReady (plasmashell on the bus) at +… ms`;
   - the screen: the wallpaper, then the panel at the bottom.
   - The first start also compiles your locale (about 1 s more).
5. Try: the launcher (bottom left), Konsole (type with the German layout; `getent hosts debian.org` checks DNS), Dolphin, System Settings. Mouse, keyboard and touch (Tablet mode) as in M2.
6. **Back** → Logs: `desktop: logging out`, then `session ended: exit 0, SessionExited 0`.
7. Share logs (Logs → *Share logs*) and send them with: the two `+… ms` times, what worked, and what didn't. If the panel never appears, also send `adb logcat -d | grep -iE "burrow|avc"`.

### M2 run 8: copy bench + split write stats (Tab S9)
Install `burrow-m2-debug-run8.apk` (no image reinstall needed).
1. Home → *Copy bench*: runs ~1 minute; the log ends with `ahb bench: … results, exit 0`.
2. Home → *foot*, type a few lines for ~20 s; then *weston-simple-shm* for ~20 s.
3. Collect:
   ```
   adb pull /sdcard/Android/data/dev.burrow.desktop/files/m2-ahb.jsonl
   adb logcat -d -s Burrow/compositor > m2-run8.txt
   ```
   (Without a computer: Logs → *Share logs*; the bench lines are in the log too.)
4. Report: both files.

### M2 run 7: subsurfaces + frame timing (Tab S9)
Install `burrow-m2-debug-run7.apk`, then Home → *Reinstall test image* (it gains `burrow-subsurfaces`). Optional: Developer options → *Show refresh rate*.
1. Home → *subsurfaces*: a dark full-screen background, an animated striped rectangle near the top left (moving diagonally, smooth) and a grey translucent box bottom right through which the background shows.
2. While it runs:
   ```
   adb shell dumpsys SurfaceFlinger --list | grep burrow      # expect burrow + 3 × burrow-layer-N
   adb shell dumpsys SurfaceFlinger | grep -iE -A2 "burrow-layer|frameRate" | head -60
   adb logcat -d -s Burrow/compositor Burrow/GUEST | tail -60 > m2-run7.txt
   ```
   The log should show `frame pacing: 120.0 Hz, ADPF on, thermal on` and, every 5 s, a `frames … work … copy … present latency …` line; `burrow-subsurfaces: N fps` from the client.
3. Let it run 1 minute, then also run *weston-simple-shm* and *foot* (type, scroll) for ~30 s each, so the stats cover a full-screen redraw and a terminal.
4. Report: whether 1 looks right, the refresh rate shown (60 or 120), the dumpsys lines and `m2-run7.txt` (or Logs → *Share logs*).

### M2 run 6: input APK (Tab S9 first)
Install `burrow-m2-debug-run6.apk`, then Home → *Reinstall test image* (the image gained a cursor theme and the Compose tables). Pick a touch mode chip, then *foot*.
1. **Keyboard (Book Cover / BT, German layout):** type `yz äöü ß` and `@` (AltGr+Q): foot shows exactly that. Logs show `keyboard layout: de`. Hold a key: it repeats at the system rate. Dead key: `^` then `e` gives `ê`. Volume keys still change the volume.
2. **Mouse or the cover's touchpad:** the pointer moves over foot as the system pointer, showing foot's cursor (I-beam over the text area; DMZ theme). Left-drag selects text; double-click selects a word; right-click does nothing in foot (no menu); wheel / two-finger swipe scrolls the scrollback (`seq 500` first). (Middle-click paste needs the primary-selection protocol: not implemented yet.)
3. **Touch, Tablet mode:** tap = click; drag selects; long-press = right click; two fingers scroll.
4. **Touch, Direct mode:** foot gets `wl_touch` and treats it like its own pointer input (what it does with it is foot's choice): note what happens, check that nothing crashes and `adb logcat | grep Burrow` shows no warnings.
5. **Touch, Touchpad mode:** an arrow cursor appears in the middle; one finger moves it relatively; tap = click; tap-then-drag selects; two-finger tap = right click; two fingers scroll. Using a mouse hides the drawn cursor, touching again shows it where the mouse left the pointer.
6. Report: anything that does not match, plus `adb logcat -d | grep -E "Burrow|AndroidRuntime" | tail -100`.

### M2 run 4: first compositor APK (Tab S9; output only, no input yet)
APKs: `burrow-m2-debug-run4.apk` (+ `burrow-m2-androidTest-run4.apk`, unchanged tests), or build them: `native/build-app-natives.sh && (cd android && ./gradlew :app:assembleDebug)`.
1. Install over the M1 build (`adb install -r …` or open the file). Home → *Reinstall test image* (the image now carries foot and weston-simple-shm; its version changes).
2. Home → *weston-simple-shm*: a full-screen window opens and shows weston's animated colour pattern (concentric rings over vertical colour stripes), moving smoothly. Back returns to Home (the client is stopped).
3. Home → *foot*: a dark terminal with a shell prompt in DejaVu Sans Mono at the tablet's scale. **Typing does nothing yet** (no keyboard until the input APK).
4. With foot open: rotate the tablet; the terminal re-lays out to the new orientation (no stretching). Press Home and come back: the terminal is shown again.
5. While a client is shown, from a computer or a root/Shizuku shell:
   ```
   adb shell dumpsys SurfaceFlinger --list | grep burrow      # expect "burrow#…" and "burrow-layer-1#…"
   adb shell dumpsys SurfaceFlinger | grep -A3 burrow-layer   # composition type: DEVICE (overlay) is ideal, CLIENT is GPU
   adb logcat -d -s Burrow/compositor Burrow/HOST Burrow/RUNTIME Burrow/GUEST > m2-run4.txt
   ```
   Without a computer: Logs → *Share logs*.
6. Report: whether 2–4 look right, anything odd (flicker, tearing, wrong colours: red and blue swapped would point at the swizzle), the `dumpsys` lines and the log.

### M1 app: proot hello and acceptance probes (Tab S9 first, then Pixel 9)
Build (or use the APKs sent in chat): `native/build-app-natives.sh && (cd android && ./gradlew :app:assembleDebug :app:assembleDebugAndroidTest)`.
1. Install both APKs:
   ```
   adb install -r android/app/build/outputs/apk/debug/app-debug.apk
   adb install -r android/app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk
   ```
2. **Manual run.** Open Burrow. In onboarding: check that the report shows the device, GPU and page size; *Install test image*; allow notifications; *Finish*. On Home:
   - *Run hello*: a notification appears while it runs; Logs shows `Linux localhost … aarch64` and `PRETTY_NAME="Debian GNU/Linux forky/sid"`; Home shows `hello: ok`.
   - *Run probes*: expected `5/5 passed` (the selected strategy's `exec-probe` counts; the other one is optional and listed as `optional failed: exec-probe[B]` if it fails; ADR-0006). Run 1 on the Tab S9 gave 3/6 (signal race, fixed since; Strategy B, under investigation). A failing exec strategy adds an `exec-probe-trace` entry (TRACE, not counted). The two `sigsys-probe` runs should now take about 10–15 s each (55 s in run 1) and print `signal state at start: SigBlk=0000000000000000`. Report → *Exec strategy* shows A or B.
   - `adb pull /sdcard/Android/data/dev.burrow.desktop/files/m1-probes.json` and attach it.
3. **Instrumented test (the acceptance run).** Without a computer: a root or Shizuku shell (`rish`) works, but Termux's own `am` shadows Android's, so put `/system/bin` first: `export PATH=/system/bin:$PATH`, then `pm install -r <path>/burrow-m1-androidTest-run3.apk` and run the `am instrument …` line below without `adb shell`.
   ```
   adb shell am instrument -w -e class dev.burrow.desktop.ProotOnDeviceTest dev.burrow.desktop.test/androidx.test.runner.AndroidJUnitRunner
   ```
   Expected: `OK (1 test)`. Details: `adb logcat -d -s BurrowM1` and `adb pull /sdcard/Android/data/dev.burrow.desktop/files/m1-instrumented.json`.
4. **Strategy B evidence:** right after *Run probes*, `adb logcat -d | grep -E "avc: denied|burrow"` (SELinux denials around the failing loader) and the `exec-probe-trace` entry of `m1-probes.json` (proot's trace of the failing exec).
5. **What to report:** both JSON files, the Report tab's *Copy JSON*, and any `burrow-sigsys:` lines from Logs (syscalls trapped on this device). Note the exec strategy each device picks (this also closes SPIKE-1).
6. DeX (Tab S9): with DeX on, open Burrow in a window, resize it, toggle DeX: the app must not restart and a running probe must continue.

### Image signing key (one-time, by the repository owner; never commit the secret key)
1. On your own machine: `minisign -G -p minisign.pub -s burrow-images.key` (choose a password; keep the `.key` file and its password offline/backed up).
2. Commit **only** the public key as `rootfs/minisign.pub`. The app reads its `RW…` line at build time; downloads switch on in the next build.
3. GitHub → repository Settings → Secrets and variables → Actions → New repository secret:
   - `MINISIGN_SECRET_KEY`: the full contents of `burrow-images.key` (both lines);
   - `MINISIGN_PASSWORD`: the password from step 1.
4. Actions → *rootfs* → Run workflow (profile `base`). It builds, signs, verifies against `rootfs/minisign.pub` and uploads to the `images` release.
5. **Repository visibility:** the app downloads anonymously, so the `images` release must be readable without a login. While the repository is private, either make it public or set `-Pburrow.imageBaseUrl=<public HTTPS base ending in />` to another host serving the same three files.
6. Check on a device: Home → *Download image* → progress, *Pause*, kill the app, *Resume download* continues from the partial file; at the end Home shows `Installed 20261215-base`, then *Run hello* prints `uname` from the real image.

### CPU placement bench (Tab S9)
APK: `burrow-m1-debug-run3.apk` (or build as above).
1. `adb install -r burrow-m1-debug-run3.apk`. Open Burrow; if the test image is not installed, *Install test image*.
2. Keep Burrow **on screen** for the whole run. Android confines apps in the background to some CPUs, which would make pinning fail or skew the numbers. Plug in the charger if you can, and close other heavy apps.
3. Home → *CPU placement bench*. It takes about a minute. Expected: `placement bench: ok (N/N runs)`, and in Logs one `placement …` line per placement, e.g. `unpinned: stat 1.2 → 125 µs; …`.
4. Report: `adb pull /sdcard/Android/data/dev.burrow.desktop/files/m1-placement.json`, or copy the `placement …` lines from Logs. If a pinned run fails, also copy its `exec [native, cpus …]` / `exit` lines.

### M0 spike APK (both devices): steps in [docs/spikes/DEVICE-RUN.md](spikes/DEVICE-RUN.md)
| Check | Device | Expected | Feeds |
|---|---|---|---|
| **Run all** → `spike1_exec_strategy_A` / `_B` (+ `spike1_exec_loop_*`) | Tab S9, Pixel 9 | B passes all; A passes unless `avc: denied … execute` appears in logcat | SPIKE-1 |
| **Run all** → `spike2_sigsys_*` | both | 0 SIGSYS deaths; `accept-interrupt`, `accept-restart` and `signal-race` checks ok (needs artifacts rebuilt after M1 patch 0003) | SPIKE-2 |
| **Run all** → `spike10_*` (probe + bench) | both | `seccomp_new_listener`, `pidfd_getfd`, `process_vm_readv` ok; record `user_notif_sync_wake_up` and the p50s | SPIKE-10 |
| **AVF** after `pm grant` → `spike3_avf` | Pixel 9 (and Tab S9 for the negative result) | Pixel: manager present, custom-image config class present | SPIKE-3/4 |
| 16 KB page-size boot, then **Run all** | Pixel 9 | `kernel_page_size` 16384, exec and SIGSYS probes still pass | SPIKE-5 |
| **Input & DeX lab** key and mouse list | both; Tab S9 also in DeX | Log shows which combinations reach the app; right-click never arrives as Back unconsumed; DeX on/off does not recreate the activity | SPIKE-9/11 |
