#!/usr/bin/env bash
# Builds the burrow-guest .deb (SPEC §6.5): burrow-agent, /usr/lib/burrow/session-start,
# /usr/lib/burrow/burrow-gpu-probe (SPIKE-8) and
# the /etc/xdg defaults in rootfs/debian/burrow-guest/.
# Usage: rootfs/debian/build-guest-deb.sh [--arch arm64|amd64] [--out DIR]
# Needs: cargo (+ target aarch64-unknown-linux-gnu and aarch64-linux-gnu-gcc for arm64 on x86_64),
#        dpkg-deb (or docker: falls back to the rootfs builder image).
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
arch=arm64 out="$root/build/guest-deb"
while [ $# -gt 0 ]; do
  case "$1" in
    --arch) arch="$2"; shift 2 ;;
    --out) out="$2"; shift 2 ;;
    *) sed -n '2,6p' "$0" >&2; exit 2 ;;
  esac
done
case "$arch" in
  arm64) target=aarch64-unknown-linux-gnu   # cross linker only off arm64 hosts (CI builds natively)
         [ "$(uname -m)" = aarch64 ] || export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc ;;
  amd64) target=x86_64-unknown-linux-gnu ;;
  *) echo "unknown arch $arch" >&2; exit 2 ;;
esac
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/rust/Cargo.toml" | head -1)"
(cd "$root/rust" && cargo build -q --release -p burrow-agent -p burrow-gpuprobe --target "$target")
mkdir -p "$out"; out="$(cd "$out" && pwd)"
mkdir -p "$root/build"; pkg="$(mktemp -d -p "$root/build" guest-deb.XXXXXX)"; trap 'rm -rf "$pkg"' EXIT
cp -a "$root/rootfs/debian/burrow-guest/." "$pkg/"
install -D -m 0755 "$root/rust/target/$target/release/burrow-agent" "$pkg/usr/bin/burrow-agent"
# SPIKE-8 Stage B step 2 (host half: burrow-bench ahb-share; Home → GPU buffer test).
install -D -m 0755 "$root/rust/target/$target/release/burrow-gpu-probe" "$pkg/usr/lib/burrow/burrow-gpu-probe"
mkdir -p "$pkg/DEBIAN"
cat > "$pkg/DEBIAN/control" <<CTRL
Package: burrow-guest
Version: $version
Architecture: $arch
Maintainer: Burrow <noreply@burrow.invalid>
Depends: dbus, dbus-bin, plasma-workspace
Section: x11
Priority: optional
Description: Burrow guest integration
 burrow-agent (host control protocol), the session start script and the
 Plasma defaults of the Burrow Android app.
CTRL
( cd "$pkg" && find etc -type f | sed 's|^|/|' ) > "$pkg/DEBIAN/conffiles"
deb="$out/burrow-guest_${version}_${arch}.deb"
if command -v dpkg-deb >/dev/null; then
  dpkg-deb --root-owner-group -Zxz --build "$pkg" "$deb" >/dev/null
else
  docker run --rm -v "$pkg:/pkg:ro" -v "$out:/out" burrow-rootfs-builder \
    dpkg-deb --root-owner-group -Zxz --build /pkg "/out/$(basename "$deb")" >/dev/null
fi
echo "$deb"
