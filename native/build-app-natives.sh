#!/usr/bin/env bash
# Build every generated artifact the Burrow app packages (none of them is committed):
#   android/native/src/main/jniLibs/arm64-v8a: libburrow_host.so (rust/burrow-android),
#                                              libburrow_bench.so (rust/burrow-bench, bionic),
#                                              libproot.so, libproot-loader.so (proot + patches)
#   android/app/src/debug/assets:              test-rootfs-arm64.tar.zst (rootfs/build-test.sh),
#                                              burrow-segv-arm64.so (tests/diag, glibc crash reporter)
# Needs: Android NDK (ANDROID_HOME or ANDROID_NDK_HOME), cargo + cargo-ndk with the
# aarch64-linux-android and aarch64-unknown-linux-gnu targets, aarch64-linux-gnu-gcc,
# mmdebstrap, zstd, docker (Debian keyring, see rootfs/keyring.sh), meson, ninja, bison.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$(ls -d "${ANDROID_HOME:-/opt/android-sdk}"/ndk/* | sort -V | tail -1)}"
jni="$root/android/native/src/main/jniLibs"
assets="$root/android/app/src/debug/assets"
mkdir -p "$jni/arm64-v8a" "$assets"

# libxkbcommon (static) for the host compositor, linked into libburrow_host.so.
"$root/native/build-xkbcommon-android.sh"
# XKB keyboard data, packaged as assets/xkb (XKB_CONFIG_ROOT at run time).
"$root/native/build-xkb-data.sh"
(cd "$root/rust" && cargo ndk -t arm64-v8a -P 37 -o "$jni" build --release -p burrow-android)
# burrow-bench for Android itself (bionic), named lib*.so so it may be executed: the native
# baseline next to the guest build that runs under proot (placement bench, SPEC §7).
(cd "$root/rust" && cargo ndk -t arm64-v8a -P 37 build --release -p burrow-bench)
install -m 0755 "$root/rust/target/aarch64-linux-android/release/burrow-bench" "$jni/arm64-v8a/libburrow_bench.so"
"$root/native/build-proot-android.sh" "$jni/arm64-v8a"
# Debug-only crash reporter preloaded into one guest program by "Diagnose KWin" (glibc, arm64).
aarch64-linux-gnu-gcc -O1 -shared -fPIC -Wall -Wextra -Wl,-z,max-page-size=16384 \
  -o "$assets/burrow-segv-arm64.so" "$root/tests/diag/burrow-segv.c"
"$root/rootfs/build-test.sh" --out "$root/build/test-rootfs"
cp "$root/build/test-rootfs/test-rootfs-arm64.tar.zst" "$assets/"
ls -la "$jni/arm64-v8a" "$assets"
