#!/usr/bin/env bash
# Build everything the M0 spike APK (android/spikes) packages. Generated files, not committed:
#   jniLibs/arm64-v8a: libproot.so, libproot-loader.so (proot + Burrow patches, bionic),
#                      libunotif-bench.so (SPIKE-10 bench, bionic, runs as an app process)
#   assets/guest:      sigsys-probe, exec-probe, unotif-bench (aarch64 glibc, run inside the guest)
#   assets:            test-rootfs-arm64.tar.gz (debian:trixie arm64 via docker export)
# Needs: Android NDK (ANDROID_HOME), aarch64-linux-gnu-gcc, docker, gawk, python3.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
app="$root/android/spikes/src/main"
jni="$app/jniLibs/arm64-v8a"; assets="$app/assets"; gen="$root/build/spike-gen"
ndk="${ANDROID_NDK_HOME:-$(ls -d "${ANDROID_HOME:-/opt/android-sdk}"/ndk/* | sort -V | tail -1)}"
ncc="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android35-clang"
gcc_a64=aarch64-linux-gnu-gcc
mkdir -p "$jni" "$assets/guest" "$gen"

"$root/native/build-proot-android.sh" "$jni"
"$ncc" -O2 -Wall -fPIE -pie -Wl,-z,max-page-size=16384 -o "$jni/libunotif-bench.so" "$root/tests/t1/unotif-bench.c"

python3 "$root/ci/gen-sigsys-policy.py" emit-c --arch arm64 --api all > "$gen/blocked.h"
$gcc_a64 -O2 -Wall -I"$gen" -o "$assets/guest/sigsys-probe" "$root/tests/sigsys/sigsys-probe.c"
$gcc_a64 -O2 -Wall -o "$assets/guest/exec-probe" "$root/tests/exec/exec-probe.c" -ldl
$gcc_a64 -O2 -Wall -o "$assets/guest/unotif-bench" "$root/tests/t1/unotif-bench.c"

if [ ! -s "$assets/test-rootfs-arm64.tar.gz" ]; then
  docker pull -q --platform linux/arm64 debian:trixie >/dev/null
  cid=$(docker create --platform linux/arm64 debian:trixie)
  docker export "$cid" | gzip -9 > "$assets/test-rootfs-arm64.tar.gz"
  docker rm "$cid" >/dev/null
fi
ls -la "$jni" "$assets" "$assets/guest"
