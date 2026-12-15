#!/usr/bin/env bash
# SPIKE-1 simulation: exec Strategy A vs B with the guest rootfs on a noexec mount
# (stand-in for Android denying executable mappings of app data). Needs docker with
# CAP_SYS_ADMIN for the tmpfs mount inside the container. MOUNTOPTS=exec for a baseline.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
proot="$("$root/ci/build-proot-host.sh" "$root/build/exec-sim/proot")"
docker run --rm -e MOUNTOPTS="${MOUNTOPTS:-noexec}" --cap-add SYS_ADMIN \
  --security-opt seccomp=unconfined --security-opt apparmor=unconfined \
  -v "$root/tests/exec:/t:ro" -v "$proot:/proot:ro" debian:trixie bash /t/exec-sim.sh /proot
