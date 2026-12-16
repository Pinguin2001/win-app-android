#!/usr/bin/env bash
# XKB keyboard data (xkeyboard-config) for the host compositor's keyboard (SPEC §6.8): the
# app copies assets/xkb to filesDir on first use and points XKB_CONFIG_ROOT at it.
# Source: Debian testing's xkb-data from the pinned snapshot (rootfs/SNAPSHOT), by SHA-256.
# Only what libxkbcommon needs to compile an RMLVO keymap is kept (rules/evdev, keycodes,
# types, compat, symbols); geometry and the X11-only rule variants are dropped.
#
# Usage: native/build-xkb-data.sh [OUT_DIR]   (default android/native/src/main/assets/xkb)
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
out="${1:-$root/android/native/src/main/assets/xkb}"
version=2.48-1
sha256=b3b59c1c304c50739f3a8f9589e08d0e1427a0de98dd132d2607ed7a62d31cb9
snapshot="$(cat "$root/rootfs/SNAPSHOT")"
url="https://snapshot.debian.org/archive/debian/$snapshot/pool/main/x/xkeyboard-config/xkb-data_${version}_all.deb"

if [ "$(cat "$out/VERSION" 2>/dev/null)" = "$version" ]; then echo "$out is up to date"; exit 0; fi

mkdir -p "$root/build"
work="$(mktemp -d -p "$root/build" xkb-data.XXXXXX)"; trap 'rm -rf "$work"' EXIT
curl -sSfL -o "$work/xkb-data.deb" "$url"
echo "$sha256  $work/xkb-data.deb" | sha256sum -c --quiet
(cd "$work" && ar x xkb-data.deb && mkdir x && tar -xf data.tar.* -C x)
src="$work/x/usr/share/X11/xkb"
rm -rf "$out" && mkdir -p "$out/rules"
cp -r "$src/keycodes" "$src/types" "$src/compat" "$src/symbols" "$out/"
cp "$src/rules/evdev" "$out/rules/"
# Symlinks (if any) become files: assets cannot hold links.
find "$out" -type l -exec sh -c 'cp --remove-destination "$(readlink -f "$1")" "$1"' _ {} \;
echo "$version" > "$out/VERSION"
echo "$out: $(find "$out" -type f | wc -l) files, $(du -sh "$out" | cut -f1)"
