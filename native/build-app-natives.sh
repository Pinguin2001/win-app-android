#!/usr/bin/env bash
# Build every generated artifact the Burrow app packages (none of them is committed):
#   android/native/src/main/jniLibs/arm64-v8a: libburrow_host.so (rust/burrow-android),
#                                              libproot.so, libproot-loader.so (proot + patches)
#   android/app/src/debug/assets:              test-rootfs-arm64.tar.zst (rootfs/build-test.sh)
# Needs: Android NDK (ANDROID_HOME or ANDROID_NDK_HOME), cargo + cargo-ndk with the
# aarch64-linux-android and aarch64-unknown-linux-gnu targets, aarch64-linux-gnu-gcc,
# mmdebstrap, zstd, docker (Debian keyring, see rootfs/keyring.sh).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$(ls -d "${ANDROID_HOME:-/opt/android-sdk}"/ndk/* | sort -V | tail -1)}"
jni="$root/android/native/src/main/jniLibs"
assets="$root/android/app/src/debug/assets"
mkdir -p "$jni/arm64-v8a" "$assets"

(cd "$root/rust" && cargo ndk -t arm64-v8a -P 35 -o "$jni" build --release -p burrow-android)
"$root/native/build-proot-android.sh" "$jni/arm64-v8a"
"$root/rootfs/build-test.sh" --out "$root/build/test-rootfs"
cp "$root/build/test-rootfs/test-rootfs-arm64.tar.zst" "$assets/"
ls -la "$jni/arm64-v8a" "$assets"
