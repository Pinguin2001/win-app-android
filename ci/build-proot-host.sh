#!/usr/bin/env bash
# Build third_party/proot + patches/proot/*.patch for the host (desktop Linux) into $1 (default: build/proot-host).
# Needs: make, gcc, libtalloc-dev. The Android build lives elsewhere (M1).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
out="${1:-$root/build/proot-host}"
rm -rf "$out"; mkdir -p "$out"
git -C "$root/third_party/proot" archive --format=tar HEAD | tar -x -C "$out"
for p in "$root"/patches/proot/*.patch; do
  [ -e "$p" ] || continue
  patch -s -d "$out" -p1 < "$p"
done
make -s -C "$out/src" -j"$(nproc)" >/dev/null
echo "$out/src/proot"
