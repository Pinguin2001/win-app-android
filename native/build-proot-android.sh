#!/usr/bin/env bash
# Build proot (+ patches/proot/*.patch) and its loader for Android arm64 with the NDK.
# Outputs libproot.so and libproot-loader.so (executables named lib*.so so the APK installer
# extracts them into nativeLibraryDir, the only place an app may execve() from; SPEC §6.3).
# Usage: native/build-proot-android.sh OUT_DIR   (needs ANDROID_NDK_HOME or ANDROID_HOME)
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
out="${1:?usage: $0 OUT_DIR}"
ndk="${ANDROID_NDK_HOME:-$(ls -d "${ANDROID_HOME:-/opt/android-sdk}"/ndk/* | sort -V | tail -1)}"
api=37
tc="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
cc="$tc/aarch64-linux-android${api}-clang"
work="$root/build/proot-android"
talloc_ver=2.4.2
talloc_sha=85ecf9e465e20f98f9950a52e9a411e14320bc555fa257d87697b7e7a9b1d8a6
pagesz="-Wl,-z,max-page-size=16384"

rm -rf "$work"; mkdir -p "$work/talloc" "$work/proot" "$out"

# talloc: one C file plus a minimal libreplace shim (native/talloc-shim).
curl -fsSL -o "$work/talloc.tgz" "https://deb.debian.org/debian/pool/main/t/talloc/talloc_${talloc_ver}.orig.tar.gz"
echo "$talloc_sha  $work/talloc.tgz" | sha256sum -c --quiet
tar -xzf "$work/talloc.tgz" -C "$work/talloc" --strip-components=1
"$cc" -O2 -fPIC -c -DTALLOC_BUILD_VERSION_MAJOR=2 -DTALLOC_BUILD_VERSION_MINOR=4 -DTALLOC_BUILD_VERSION_RELEASE=2 \
  -I"$root/native/talloc-shim" -I"$work/talloc" "$work/talloc/talloc.c" -o "$work/talloc/talloc.o"
"$tc/llvm-ar" rcs "$work/talloc/libtalloc.a" "$work/talloc/talloc.o"

# proot sources + Burrow patches.
git -C "$root/third_party/proot" archive --format=tar HEAD | tar -x -C "$work/proot"
for p in "$root"/patches/proot/*.patch; do patch -s -d "$work/proot" -p1 < "$p"; done

make -s -C "$work/proot/src" -j"$(nproc)" proot loader/loader \
  AWK=gawk CC="$cc" STRIP="$tc/llvm-strip" OBJCOPY="$tc/llvm-objcopy" \
  PROOT_UNBUNDLE_LOADER=/nonexistent CFLAGS='-Wall -O2 -Wno-error=implicit-function-declaration -DPROOT_UNBUNDLE_LOADER=\"/nonexistent\"' \
  CPPFLAGS="-D_FILE_OFFSET_BITS=64 -D_GNU_SOURCE -I. -I$work/talloc" \
  LDFLAGS="-L$work/talloc -ltalloc -Wl,-z,noexecstack $pagesz" >/dev/null

install -m 0755 "$work/proot/src/proot" "$out/libproot.so"
install -m 0755 "$work/proot/src/loader/loader" "$out/libproot-loader.so"
"$tc/llvm-strip" "$out/libproot.so"
echo "built: $out/libproot.so $out/libproot-loader.so"
