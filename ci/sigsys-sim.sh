#!/usr/bin/env bash
# SIGSYS catch-all test (SPEC §6.3.1) on desktop Linux.
#
# 1. Policy coverage: every syscall Android traps on arm64 has a reviewed entry.
# 2. Control: a program under the Android-equivalent filter dies of SIGSYS.
# 3. For each API level: proot runs sigsys-probe, which installs the filter
#    inside the tracee and calls every blocked syscall; nothing may die of SIGSYS.
#    Run twice: plain, and with the session's options (-0 --sysvipc).
# 4. A guest's own seccomp filter (Firefox's sandbox): its SIGSYS reach its handler, also
#    after the program created threads.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
build="$root/build/sigsys-sim"
arch="$(uname -m)"; [ "$arch" = aarch64 ] && arch=arm64
mkdir -p "$build"

python3 "$root/ci/gen-sigsys-policy.py" check
proot="$("$root/ci/build-proot-host.sh" "$build/proot")"
export PROOT_TMP_DIR="$build/tmp"; mkdir -p "$PROOT_TMP_DIR"
art_mask="$build/art-sigmask"
cc -O2 -Wall -o "$art_mask" "$root/tests/sigsys/art-sigmask.c"

fail=0
for api in 35 36 main; do
  d="$build/$api"; mkdir -p "$d"
  python3 "$root/ci/gen-sigsys-policy.py" emit-c --arch "$arch" --api "$api" > "$d/blocked.h"
  cc -O2 -Wall -I"$d" -o "$d/sigsys-sim" "$root/tests/sigsys/sigsys-sim.c"
  cc -O2 -Wall -I"$d" -o "$d/sigsys-probe" "$root/tests/sigsys/sigsys-probe.c"

  # Control: without proot the filter must kill the program.
  set +e; "$d/sigsys-sim" "$d/sigsys-probe" >/dev/null 2>&1; rc=$?; set -e
  if [ "$rc" -ne $((128 + 31)) ]; then echo "API $api control: expected death by SIGSYS (159), got $rc"; fail=1; fi

  for opts in "" "-0 --sysvipc"; do
    log="$d/probe${opts:+-session}.log"
    set +e
    # As on a device: proot starts with the signal mask of an Android app process (ART blocks
    # SIGPIPE, SIGQUIT, SIGUSR1), which PROOT_BURROW_RESET_SIGNALS clears (patches/proot/0004).
    BURROW_SIGSYS_LOG=1 PROOT_BURROW_RESET_SIGNALS=1 "$art_mask" "$proot" $opts -r / "$d/sigsys-sim" "$d/sigsys-probe" > "$log" 2>&1; rc=$?
    set -e
    echo "API $api proot ${opts:-(plain)}: $(grep '^summary' "$log" || echo 'no summary') -> exit $rc"
    case "$rc" in
      0) ;;
      3) fail=1; grep -E "SIGNAL-DEFERRED|HUNG" "$log" | sed "s/^/    /" ;;  # a signal could not interrupt an emulated call
      *) fail=1; grep -E "KILLED|WRONG" "$log" | head -20 || true ;;
    esac
  done
done
# A guest filter's SIGSYS (nonzero SECCOMP_RET_DATA) belong to the guest (patches/proot/0007),
# also after a new thread made the kernel reset the guest's handler (0008).
gf="$build/guest-filter"; cc -O2 -Wall -pthread -o "$gf" "$root/tests/sigsys/guest-filter.c"
set +e; out="$(PROOT_BURROW_RESET_SIGNALS=1 "$art_mask" "$proot" -r / "$d/sigsys-sim" "$gf" 2>&1)"; rc=$?; set -e
echo "guest filter under proot: $(echo "$out" | grep '^guest-filter' || echo "$out" | tail -1) -> exit $rc"
[ "$rc" -eq 0 ] || fail=1

[ "$fail" -eq 0 ] && echo "sigsys-sim: PASS (no process died of SIGSYS; signals interrupt and restart emulated calls)" || { echo "sigsys-sim: FAIL"; exit 1; }
