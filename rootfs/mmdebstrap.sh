#!/usr/bin/env bash
# mmdebstrap inside the rootfs builder container (rootfs/Dockerfile.builder), so packages are
# unpacked by Debian's own tar and dpkg on a Debian system, whatever the host is.
# Usage: rootfs/mmdebstrap.sh MMDEBSTRAP_ARGS...   (arguments are passed through unchanged)
#        rootfs/mmdebstrap.sh --chown-to-caller DIR  (after a build by a non-root caller: the
#        tree belongs to root; hand it to the caller so the host-side steps can edit and pack it.
#        Ownership is not part of the image: the tarballs record every file as 0:0. Setuid and
#        setgid bits are: they are restored after the chown.)
# Every path they use must lie inside the repository,
# which is mounted at the same path. MMDEBSTRAP=mmdebstrap runs the host's mmdebstrap instead
# (a Debian testing host or CI container).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
img=burrow-rootfs-builder
if [ "${1:-}" = --chown-to-caller ]; then
  dir="$(cd "${2:?--chown-to-caller DIR}" && pwd)"
  if [ "$(id -u)" = 0 ] || [ "${MMDEBSTRAP:-docker}" != docker ]; then exit 0; fi
  # chown clears setuid/setgid bits; put them back so the image keeps sudo, su, passwd...
  exec docker run --rm -v "$dir:$dir" "$img" sh -ec '
    find "$1" -type f -perm /6000 -printf "%m %p\n" > /tmp/setid
    chown -R "$2" "$1"
    while read -r m p; do chmod "$m" "$p"; done < /tmp/setid' sh "$dir" "$(id -u):$(id -g)"
fi
if [ "${MMDEBSTRAP:-docker}" != docker ]; then exec "$MMDEBSTRAP" "$@"; fi
docker image inspect "$img" >/dev/null 2>&1 || docker build -q -t "$img" -f "$root/rootfs/Dockerfile.builder" "$root/rootfs" >/dev/null
# An HTTPS proxy on the host (a sandboxed builder) is reached through the host network. A proxy
# that re-terminates TLS needs its CA: BURROW_BUILD_CA names a PEM bundle that replaces the
# container's trust store for this run.
extra=()
if [ -n "${HTTPS_PROXY:-${https_proxy:-}}" ]; then
  extra+=(--network host -e HTTPS_PROXY -e https_proxy -e HTTP_PROXY -e http_proxy -e NO_PROXY -e no_proxy)
fi
if [ -n "${BURROW_BUILD_CA:-}" ]; then
  extra+=(-v "$BURROW_BUILD_CA:/etc/ssl/certs/ca-certificates.crt:ro")
fi
# Root mode mounts /proc, /sys and /dev inside the chroot: needs CAP_SYS_ADMIN, nothing more.
exec docker run --rm --cap-add SYS_ADMIN --security-opt apparmor=unconfined --security-opt seccomp=unconfined \
  "${extra[@]}" -e SOURCE_DATE_EPOCH -v "$root:$root" -w "$root" "$img" mmdebstrap "$@"
