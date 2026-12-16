#!/usr/bin/env bash
# Cross-builds libxkbcommon as a static library for Android arm64, for burrow-compositor
# (Smithay's keyboard links -lxkbcommon; a static archive keeps libburrow_host.so a single .so).
# The source is Debian testing's, from the pinned snapshot (rootfs/SNAPSHOT), checked by SHA-256.
#
# Usage: native/build-xkbcommon-android.sh [OUT_DIR]   (default build/android/xkbcommon)
# Output: OUT_DIR/lib/libxkbcommon.a, OUT_DIR/include. Needs: Android NDK, meson, ninja, bison.
# At run time XKB data comes from XKB_CONFIG_ROOT (set by burrow-android).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
out="${1:-$root/build/android/xkbcommon}"
version=1.13.1
sha256=6802621c81b674e468d2346a8f6d9a48ba5c154b72434a1c9e1a3eaa29f36fb5
api=37
snapshot="$(cat "$root/rootfs/SNAPSHOT")"
url="https://snapshot.debian.org/archive/debian/$snapshot/pool/main/libx/libxkbcommon/libxkbcommon_$version.orig.tar.gz"

ndk="${ANDROID_NDK_HOME:-$(ls -d "${ANDROID_HOME:-/opt/android-sdk}"/ndk/* | sort -V | tail -1)}"
bin="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
[ -x "$bin/clang" ] || { echo "NDK not found (set ANDROID_NDK_HOME)" >&2; exit 1; }

if [ -f "$out/lib/libxkbcommon.a" ] && [ "$(cat "$out/.version" 2>/dev/null)" = "$version-$api" ]; then
  echo "$out/lib/libxkbcommon.a is up to date"; exit 0
fi

mkdir -p "$root/build"
work="$(mktemp -d -p "$root/build" xkbcommon.XXXXXX)"; trap 'rm -rf "$work"' EXIT
curl -sSfL -o "$work/src.tar.gz" "$url"
echo "$sha256  $work/src.tar.gz" | sha256sum -c --quiet
mkdir "$work/src" && tar -xzf "$work/src.tar.gz" -C "$work/src" --strip-components=1

cat > "$work/cross.txt" <<EOF
[binaries]
c = '$bin/aarch64-linux-android$api-clang'
ar = '$bin/llvm-ar'
strip = '$bin/llvm-strip'
[host_machine]
system = 'android'
cpu_family = 'aarch64'
cpu = 'armv8-a'
endian = 'little'
EOF

meson setup "$work/build" "$work/src" --cross-file "$work/cross.txt" \
  --prefix "$out" --libdir lib --buildtype release -Ddefault_library=static -Db_pie=true \
  -Denable-tools=false -Denable-x11=false -Denable-wayland=false -Denable-docs=false \
  -Denable-xkbregistry=false -Denable-bash-completion=false \
  -Dxkb-config-root=/system/usr/share/X11/xkb -Dx-locale-root=/system/usr/share/X11/locale \
  -Dxkb-config-extra-path=/system/etc/xkb -Dxkb-config-versioned-extensions-path=/system/usr/share/X11/xkb.d \
  -Dxkb-config-unversioned-extensions-path=/system/usr/share/xkeyboard-config.d \
  > "$work/setup.log" || { cat "$work/setup.log"; exit 1; }
ninja -C "$work/build" > "$work/build.log" || { tail -40 "$work/build.log"; exit 1; }
rm -rf "$out" && meson install -C "$work/build" --quiet
echo "$version-$api" > "$out/.version"
echo "$out/lib/libxkbcommon.a ($(du -h "$out/lib/libxkbcommon.a" | cut -f1)), libxkbcommon $version, API $api"
