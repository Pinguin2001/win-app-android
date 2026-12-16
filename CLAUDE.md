# CLAUDE.md: working rules for this repository

This repo builds **Burrow**: an Android 17+ app (minSdk 37, ADR-0007) that runs a full KDE Plasma 6 desktop. It uses an AVF microVM or proot backend and a native Wayland host compositor.
**`SPEC.md` is the source of truth.** Read it fully before your first change in a session, and re-read the section you are implementing before starting it.

## How to work
1. **Milestones are sequential** (SPEC §11). Do not start Mn+1 work until Mn's acceptance criteria are met, or are explicitly marked "pending device check" in `docs/progress.md`. Exception: M0 spike prototypes may touch any area.
2. **Spikes before dependent code.** If a task relies on an item marked `[SPIKE-n]` and its report in `docs/spikes/` is missing or not GO, do the spike first, or stop and ask.
3. **Keep `docs/progress.md` current.** Update it in the same commit as the work: tick items and link evidence (test names, CI run, screenshot path). Never tick an acceptance criterion without evidence.
4. **Deviating from the spec.** Write an ADR in `docs/adr/NNNN-title.md` (context, decision, consequences) and update `SPEC.md` in the same commit. Do not silently diverge.
5. **No device in the cloud sandbox.** Verify on desktop Linux wherever possible: `burrow-devhost` plus a Debian container (SPEC §10.2). For anything that needs a phone, ship a test APK or test path and write precise manual steps in `docs/progress.md` under "Needs device check".
6. **Performance is the north star** (SPEC §1, §5 rule 5, §7). Do not add a layer, copy, thread hop or process hop without a measured reason. Any change to proot, the loader, the compositor hot path or the image states its `burrow-bench` before/after numbers in the commit or PR, or explains why it cannot be measured yet.
7. **Two primary devices:** Galaxy Tab S9 (proot, Adreno 740, DeX) and Pixel 9 (AVF and proot, Mali-G715). proot MUST keep working on both; never gate a feature on AVF alone.
8. Small, focused commits. Conventional prefixes (`feat:`, `fix:`, `build:`, `docs:`, `test:`, `spike:`).

## Code conventions
- **Kotlin:** UI and Android lifecycle only. Compose + Material 3, coroutines/Flow, no Java, no RxJava. Keep business logic in testable plain classes.
- **Rust:** all native code (host and guest), in the single workspace under `/rust`. No `unsafe` outside FFI/NDK modules, each with a `// SAFETY:` comment. `clippy -D warnings`, `rustfmt`.
- `burrow-compositor` MUST stay platform-agnostic (no `ndk`/`jni` imports) so it builds and tests on x86_64 Linux. Android-specific code goes in `burrow-android`.
- **JNI surface:** keep it small. Batch high-rate input through a direct `ByteBuffer` ring, not per-event JNI calls.
- **ELF:** every native artifact in the APK MUST be 16 KB page-aligned (`ci/check-elf-align.sh`).
- **No network listeners.** IPC goes only through Unix sockets in app-private directories, or vsock.
- Pin all dependency versions (`gradle/libs.versions.toml`, `Cargo.lock` committed, git submodules at fixed commits).

## Commands
Fill these in as each piece lands, and keep them accurate.
```
# Rust (host-side tests)
cd rust && cargo fmt --check && cargo clippy --workspace -- -D warnings && cargo test --workspace
# Rust (Android .so)
cd rust && cargo ndk -t arm64-v8a -o ../android/native/src/main/jniLibs build --release -p burrow-android
# All generated app artifacts (libburrow_host.so, libproot*.so, debug test rootfs); run before Gradle
native/build-app-natives.sh
# Android (connectedDebugAndroidTest needs a device: the M1 acceptance test ProotOnDeviceTest)
cd android && ./gradlew lint testDebugUnitTest assembleDebug assembleDebugAndroidTest
# Test rootfs (tiny, no qemu): arm64 for the APK, amd64 for the desktop simulation
rootfs/build-test.sh [--arch arm64|amd64] [--out DIR]
# M1 device path simulated on desktop (installer + ProotSpec + proot + Android seccomp filter)
ci/proot-hello-sim.sh
# Host compositor on desktop (headless; clients use WAYLAND_DISPLAY=<socket path>); needs libxkbcommon-dev
cd rust && cargo run --release -p burrow-devhost -- --socket /tmp/burrow-0 --control /tmp/burrow-ctl --size 1280x800 --scale 1.5
echo "screenshot /tmp/shot.png" | socat - UNIX-CONNECT:/tmp/burrow-ctl   # also: motion X Y, button 272 1, key 30 1, resize W H S, layers, stats, quit
# M2 device path simulated on desktop (test rootfs clients under proot + Android filter → devhost)
ci/compositor-sim.sh
# M3 device path simulated on desktop (full amd64 image: Plasma under proot + Android filter, uid 1000, fake /proc → devhost)
ci/plasma-proot-sim.sh [FULL_AMD64_TARBALL]
# libxkbcommon for Android (static; run by native/build-app-natives.sh; needs meson, ninja, bison)
native/build-xkbcommon-android.sh
# Devhost integration test (Plasma; M3, SPEC §10.2 steps 1–4; docker; first run builds the full amd64 image, ~7 min)
ci/devhost-plasma-test.sh [IMAGE_TARBALL]
# Burrow's KWin 6.8 .debs for the host arch (ADR-0010; docker, ~25 min, cached under build/kwin-deb; prints the .deb paths)
rootfs/debian/build-kwin-deb.sh [--out DIR]
# Rootfs (burrow-guest .deb: rootfs/debian/build-guest-deb.sh --arch arm64|amd64 --out DIR)
rootfs/build.sh --arch arm64 [--profile base|full] [--deb FILE.deb]... --out out/rootfs [--sign KEY]   # docker + host qemu-user binfmt (F flag); mmdebstrap runs in rootfs/Dockerfile.builder; behind a TLS-intercepting proxy set BURROW_BUILD_CA=<pem>
ci/check-apk-size.sh <apk> [MAX_MB]              # APK size budget (default 30 MB)
# M0 spikes (desktop; docker must be running)
python3 ci/gen-sigsys-policy.py check            # bionic seccomp lists vs ci/sigsys-policy.tsv
ci/sigsys-sim.sh                                 # proot + patches under an Android-equivalent TRAP filter
ci/arm64-vm.sh [7.3|5.15]                        # same on arm64 kernels in a QEMU VM (ART signal mask, static arm64 proot)
ci/exec-sim.sh                                   # exec Strategy A vs B on a noexec rootfs (MOUNTOPTS=exec for baseline)
ci/check-elf-align.sh <apk>                      # 16 KB p_align check of lib/ in an APK
python3 ci/check-guest-elf-align.py --min 0x4000 <debs-or---root DIR>
# Patched KWin (ADR-0005): build + nested GL test on desktop (needs the bake-off images: ci/bakeoff.sh build)
ci/build-kwin.sh [build|test]
# Spike APK (needs NDK r30, aarch64-linux-gnu-gcc, gawk, docker); device steps: docs/spikes/DEVICE-RUN.md
native/build-spike-artifacts.sh && (cd android && ./gradlew :spikes:assembleDebug)
```

## Don'ts
- Don't add VNC, RDP or X11-server-in-app fallbacks. They are a non-goal (SPEC §2.2).
- Don't add analytics or telemetry SDKs.
- Don't commit signing keys, the minisign secret key, or downloaded images.
- Don't raise `minSdk` or lower `targetSdk` without an ADR.
