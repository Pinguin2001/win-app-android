#!/usr/bin/env bash
# SIGSYS catch-all test (SPEC §6.3.1) on desktop Linux.
#
# 1. Policy coverage: every syscall Android traps on arm64 has a reviewed entry.
# 2. Control: a program under the Android-equivalent filter dies of SIGSYS.
# 3. For each API level: proot runs sigsys-probe, which installs the filter
#    inside the tracee and calls every blocked syscall; nothing may die of SIGSYS.
#    Run twice: plain, and with the session's options (-0 --sysvipc).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
build="$root/build/sigsys-sim"
arch="$(uname -m)"; [ "$arch" = aarch64 ] && arch=arm64
mkdir -p "$build"

python3 "$root/ci/gen-sigsys-policy.py" check
proot="$("$root/ci/build-proot-host.sh" "$build/proot")"
export PROOT_TMP_DIR="$build/tmp"; mkdir -p "$PROOT_TMP_DIR"

fail=0; deferred=0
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
    BURROW_SIGSYS_LOG=1 "$proot" $opts -r / "$d/sigsys-sim" "$d/sigsys-probe" > "$log" 2>&1; rc=$?
    set -e
    echo "API $api proot ${opts:-(plain)}: $(grep '^summary' "$log" || echo 'no summary') -> exit $rc"
    case "$rc" in 0) ;; 3) deferred=1; grep -E "SIGNAL-DEFERRED" "$log" | sed "s/^/    /" ;; *) fail=1; grep -E "KILLED" "$log" | head -20 || true ;; esac
  done
done
[ "$deferred" -eq 0 ] || echo "sigsys-sim: WARNING: signal deferral in blocking emulations (known proot issue, see docs/spikes/SPIKE-2)"
[ "$fail" -eq 0 ] && echo "sigsys-sim: PASS (no process died of SIGSYS)" || { echo "sigsys-sim: FAIL"; exit 1; }
