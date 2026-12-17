#!/usr/bin/env bash
# Builds Burrow's Mesa (SPEC §6.5, §6.7 Tier G1, ADR-0014): Debian's own mesa source package
# from testing at the pinned snapshot (rootfs/SNAPSHOT), configured with
# -Dfreedreno-kmds=msm,kgsl so Turnip also drives Adreno through Android's KGSL kernel
# interface (/dev/kgsl-3d0, open to apps). Debian builds msm only. Zink on Turnip then gives
# KWin and GL apps the GPU under proot. Adds the marker /usr/share/burrow/mesa-kgsl. The
# version gets a "+burrow1" suffix, so apt keeps it over Debian's build.
# Usage: rootfs/debian/build-mesa-deb.sh [--out DIR]   -> prints the .deb paths, one per line
# Only the binary packages the image installs are kept (they depend on each other's exact
# version): mesa-libgallium libgl1-mesa-dri libegl-mesa0 libglx-mesa0 libgbm1 mesa-vulkan-drivers.
# Builds for the host's architecture in a Debian testing container (CI: on the arm64 runner).
# Results are cached under DIR/<key>, keyed by the version and this script.
# Needs: docker. Behind a TLS-intercepting proxy set BURROW_BUILD_CA=<pem> (as rootfs/build.sh).
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
out="$root/build/mesa-deb"
MESA_VERSION="26.2.8-2"
BURROW_SUFFIX="+burrow1"
KEEP="mesa-libgallium libgl1-mesa-dri libegl-mesa0 libglx-mesa0 libgbm1 mesa-vulkan-drivers"
while [ $# -gt 0 ]; do
  case "$1" in
    --out) out="$2"; shift 2 ;;
    *) sed -n '2,12p' "$0" >&2; exit 2 ;;
  esac
done
snapshot="$(cat "$root/rootfs/SNAPSHOT")"
key="$( { echo "$MESA_VERSION$BURROW_SUFFIX $snapshot $(uname -m)"; cat "$0"; } | sha256sum | cut -c1-16)"
dest="$out/$key"
if ls "$dest"/*.deb >/dev/null 2>&1; then ls "$dest"/*.deb; exit 0; fi
mkdir -p "$out"; out="$(cd "$out" && pwd)"; dest="$out/$key"
work="$(mktemp -d -p "$out" work.XXXXXX)"; trap 'rm -rf "$work"' EXIT

extra=()
if [ -n "${HTTPS_PROXY:-${https_proxy:-}}" ]; then
  extra+=(--network host -e HTTPS_PROXY -e https_proxy -e HTTP_PROXY -e http_proxy -e NO_PROXY -e no_proxy)
fi
if [ -n "${BURROW_BUILD_CA:-}" ]; then
  extra+=(-v "$BURROW_BUILD_CA:/usr/local/share/burrow-build-ca.crt:ro" -e BURROW_CA=/usr/local/share/burrow-build-ca.crt)
fi
docker run --rm "${extra[@]}" -v "$work:/work" -w /work \
  -e MESA_VERSION="$MESA_VERSION" -e BURROW_SUFFIX="$BURROW_SUFFIX" -e SNAPSHOT="$snapshot" -e KEEP="$KEEP" \
  -e OWNER="$(id -u):$(id -g)" \
  debian:testing bash -euo pipefail -c '
    # The tree goes back to the caller (a non-root CI runner must move and delete it).
    trap "chown -R \$OWNER /work" EXIT
    scheme=http; [ -n "${BURROW_CA:-}" ] && scheme=https
    mirror="$scheme://snapshot.debian.org/archive/debian/$SNAPSHOT"
    : > /etc/apt/sources.list.d/debian.sources
    export DEBIAN_FRONTEND=noninteractive
    [ -z "${BURROW_CA:-}" ] || echo "Acquire::https::CAInfo \"$BURROW_CA\";" > /etc/apt/apt.conf.d/99burrow-ca
    printf "%s\n" "deb [check-valid-until=no] $mirror testing main" \
      "deb-src [check-valid-until=no] $mirror testing main" > /etc/apt/sources.list
    apt-get -q update >/dev/null
    apt-get -qy install --no-install-recommends build-essential devscripts fakeroot ca-certificates xz-utils >/dev/null
    apt-get -q source --only-source "mesa=$MESA_VERSION" >/dev/null
    cd mesa-*/
    # Turnip over KGSL as well as msm. The freedreno gallium driver ignores kgsl (meson.options).
    grep -q -- "-Dtools=drm-shim" debian/rules
    sed -i "s/^\(\t-Dtools=drm-shim \\\\\)$/\1\n\t-Dfreedreno-kmds=msm,kgsl \\\\/" debian/rules
    grep -q -- "-Dfreedreno-kmds=msm,kgsl" debian/rules || { echo "rules edit failed" >&2; exit 1; }
    mkdir -p debian/burrow && : > debian/burrow/mesa-kgsl
    echo "debian/burrow/mesa-kgsl usr/share/burrow/" >> debian/mesa-vulkan-drivers.install
    DEBEMAIL="noreply@burrow.invalid" DEBFULLNAME="Burrow" \
      dch -v "${MESA_VERSION}${BURROW_SUFFIX}" -D unstable "Burrow: Turnip over KGSL too (-Dfreedreno-kmds=msm,kgsl), for Adreno under proot on Android."
    apt-get -qy build-dep --no-install-recommends ./ >/dev/null
    DEB_BUILD_OPTIONS="nocheck nodoc noautodbgsym parallel=$(nproc)" dpkg-buildpackage -b -uc -us > /work/build.log 2>&1 \
      || { tail -60 /work/build.log; exit 1; }
    mkdir -p /work/debs
    for p in $KEEP; do cp ../${p}_*.deb /work/debs/; done
    # The KGSL backend is in: the Turnip driver carries its ioctl code.
    dpkg-deb -x /work/debs/mesa-vulkan-drivers_*.deb /tmp/mvd
    grep -q "kgsl" /tmp/mvd/usr/lib/*/libvulkan_freedreno.so || { echo "Turnip has no KGSL backend" >&2; exit 1; }
  ' >&2  # stdout carries only the .deb paths (callers read it)
mkdir -p "$dest"
mv "$work"/debs/*.deb "$dest/"
ls "$dest"/*.deb
