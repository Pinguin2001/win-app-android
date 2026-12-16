#!/usr/bin/env bash
# Builds Burrow's KWin (ADR-0005): Debian's own kwin source package from experimental at the
# pinned snapshot (rootfs/SNAPSHOT), with patches/kwin/*.patch added to its quilt series and the
# marker /usr/share/burrow/kwin-surfaceless (session-start then selects surfaceless GL). The
# version gets a "+burrow1" suffix, so apt keeps it over Debian's build.
# Usage: rootfs/debian/build-kwin-deb.sh [--out DIR]   -> prints the .deb paths, one per line
# Builds for the host's architecture in a Debian testing container (CI: on the arm64 runner).
# Results are cached under DIR/<key>, keyed by the version, the patches and this script.
# Needs: docker. Behind a TLS-intercepting proxy set BURROW_BUILD_CA=<pem> (as rootfs/build.sh).
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
out="$root/build/kwin-deb"
KWIN_VERSION="4:6.8.4-1"
BURROW_SUFFIX="+burrow1"
while [ $# -gt 0 ]; do
  case "$1" in
    --out) out="$2"; shift 2 ;;
    *) sed -n '2,9p' "$0" >&2; exit 2 ;;
  esac
done
snapshot="$(cat "$root/rootfs/SNAPSHOT")"
key="$( { echo "$KWIN_VERSION$BURROW_SUFFIX $snapshot $(uname -m)"; cat "$0" "$root/rootfs/apt/pin-plasma-6.8.sh" "$root"/patches/kwin/*.patch; } | sha256sum | cut -c1-16)"
dest="$out/$key"
if ls "$dest"/*.deb >/dev/null 2>&1; then ls "$dest"/*.deb; exit 0; fi
mkdir -p "$out"; out="$(cd "$out" && pwd)"; dest="$out/$key"
work="$(mktemp -d -p "$out" work.XXXXXX)"; trap 'rm -rf "$work"' EXIT
cp "$root"/patches/kwin/*.patch "$root/rootfs/apt/pin-plasma-6.8.sh" "$work/"

extra=()
if [ -n "${HTTPS_PROXY:-${https_proxy:-}}" ]; then
  extra+=(--network host -e HTTPS_PROXY -e https_proxy -e HTTP_PROXY -e http_proxy -e NO_PROXY -e no_proxy)
fi
if [ -n "${BURROW_BUILD_CA:-}" ]; then
  extra+=(-v "$BURROW_BUILD_CA:/usr/local/share/burrow-build-ca.crt:ro" -e BURROW_CA=/usr/local/share/burrow-build-ca.crt)
fi
docker run --rm "${extra[@]}" -v "$work:/work" -w /work \
  -e KWIN_VERSION="$KWIN_VERSION" -e BURROW_SUFFIX="$BURROW_SUFFIX" -e SNAPSHOT="$snapshot" \
  -e OWNER="$(id -u):$(id -g)" \
  debian:testing bash -euo pipefail -c '
    # The tree goes back to the caller (a non-root CI runner must move and delete it).
    trap "chown -R \$OWNER /work" EXIT
    # Without a proxy CA, plain http: the base image has no trust store, and apt checks the
    # Release signatures either way.
    scheme=http; [ -n "${BURROW_CA:-}" ] && scheme=https
    mirror="$scheme://snapshot.debian.org/archive/debian/$SNAPSHOT"
    : > /etc/apt/sources.list.d/debian.sources
    export DEBIAN_FRONTEND=noninteractive
    # A TLS-intercepting proxy: apt trusts its CA (the base image has no trust store yet).
    [ -z "${BURROW_CA:-}" ] || echo "Acquire::https::CAInfo \"$BURROW_CA\";" > /etc/apt/apt.conf.d/99burrow-ca
    printf "%s\n" "deb [check-valid-until=no] $mirror testing main" \
      "deb [check-valid-until=no] $mirror experimental main" \
      "deb-src [check-valid-until=no] $mirror experimental main" > /etc/apt/sources.list
    apt-get -q update >/dev/null
    # Plasma 6.8 comes from experimental; everything else (Qt, Frameworks) from testing.
    sh /work/pin-plasma-6.8.sh
    apt-get -qy install --no-install-recommends build-essential devscripts quilt fakeroot ca-certificates >/dev/null
    apt-get -q source --only-source "kwin=$KWIN_VERSION" >/dev/null
    cd kwin-*/
    mkdir -p debian/patches; n=0
    for p in /work/*.patch; do
      n=$((n + 1)); cp "$p" "debian/patches/burrow-$n.patch"; echo "burrow-$n.patch" >> debian/patches/series
    done
    QUILT_PATCHES=debian/patches quilt push -aq >/dev/null && QUILT_PATCHES=debian/patches quilt pop -aq >/dev/null
    mkdir -p debian/burrow && : > debian/burrow/kwin-surfaceless
    echo "debian/burrow/kwin-surfaceless usr/share/burrow/" >> debian/kwin-wayland.install
    DEBEMAIL="noreply@burrow.invalid" DEBFULLNAME="Burrow" \
      dch -v "${KWIN_VERSION}${BURROW_SUFFIX}" -D experimental "Burrow: patches/kwin (ADR-0005): surfaceless GL readback, shm overlay layers, no udev monitor needed."
    apt-get -qy build-dep --no-install-recommends ./ >/dev/null
    DEB_BUILD_OPTIONS="nocheck nodoc noautodbgsym parallel=$(nproc)" dpkg-buildpackage -b -uc -us > /work/build.log 2>&1 \
      || { tail -60 /work/build.log; exit 1; }
    mkdir -p /work/debs
    for d in ../*.deb; do
      case "$d" in *-dev_*|*dbgsym*) ;; *) cp "$d" /work/debs/ ;; esac
    done
  ' >&2  # stdout carries only the .deb paths (callers read it)
mkdir -p "$dest"
mv "$work"/debs/*.deb "$dest/"
ls "$dest"/*.deb
