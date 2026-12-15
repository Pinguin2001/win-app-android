#!/usr/bin/env bash
# Desktop simulation of the M1 device path (SPEC §11 M1, §10.3) on x86_64 Linux:
#  1. rootfs/build-test.sh --arch amd64 builds the same test rootfs as the APK bundles;
#  2. burrow-runtime's installer extracts it (images/<ver>/rootfs + atomic `current`);
#  3. burrow-runtime's ProotSpec builds each command (the JSON the app sends over JNI);
#  4. proot (third_party/proot + patches/proot) runs it; the first guest process installs an
#     Android-equivalent seccomp TRAP filter (tests/sigsys/sigsys-sim.c) that every guest
#     process inherits, as on a device. (The tracer itself stays unfiltered: on a device it is
#     bionic-built and only makes allowed syscalls; this host build uses desktop glibc.)
# Runs: hello (uname + os-release), exec-probe with Strategy A and B, sigsys-probe as root
# and as uid 1000, burrow-bench. Exits non-zero if any fails or a process dies of SIGSYS.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
b="$root/build/hello-sim"
mkdir -p "$b"
proot="$("$root/ci/build-proot-host.sh" "$b/proot" 2>/dev/null)"
loader="$b/proot/src/loader/loader"
python3 "$root/ci/gen-sigsys-policy.py" emit-c --arch x86_64 --api main > "$b/blocked.h"
cc -O2 -Wall -static -I"$b" -o "$b/sigsys-sim" "$root/tests/sigsys/sigsys-sim.c"
[ -s "$b/test-rootfs-amd64.tar.zst" ] || "$root/rootfs/build-test.sh" --arch amd64 --out "$b" >/dev/null
(cd "$root/rust" && cargo build -q --release -p burrow-runtime --example burrow-rt)
rt="$root/rust/target/release/examples/burrow-rt"

files="$b/files"; cache="$b/cache"
rm -rf "$files" "$cache"; mkdir -p "$files" "$cache"
echo "install: $("$rt" install "$b/test-rootfs-amd64.tar.zst" "$files/images" sim)"
install -m 0555 "$b/sigsys-sim" "$files/images/sim/rootfs/opt/burrow-tests/sigsys-sim"

fail=0
run() { # name strategy(Direct|Memfd) identity(root|user) command...
  local name="$1" strategy="$2" ident="$3"; shift 3
  python3 - "$b/spec.json" "$proot" "$loader" "$files" "$cache" "$strategy" "$ident" "$@" <<'PY'
import json, sys
out, proot, loader, files, cache, strategy, ident, *cmd = sys.argv[1:]
spec = {
    "proot": proot, "loader": loader, "prootTmp": f"{cache}/proot-tmp",
    "rootfs": f"{files}/images/current/rootfs", "home": f"{files}/home",
    "runDir": f"{files}/run", "tmpDir": f"{files}/tmp",
    "identity": "FakeRoot" if ident == "root" else {"User": {"uid": 1000, "gid": 1000}},
    "execStrategy": strategy, "sigsysLog": True, "command": cmd,
}
json.dump(spec, open(out, "w"))
PY
  mkdir -p "$cache/proot-tmp" "$files/home" "$files/run/shm" "$files/tmp"
  "$rt" proot-cmd "$b/spec.json" > "$b/cmd.json"
  local log="$b/$name-$strategy-$ident.log" rc=0
  # Same as ProcessBuilder in ProotRuntime: a cleared environment plus the HostCommand's, and the
# signal mask an Android app process hands to its children.
  python3 - "$b/cmd.json" > "$log" 2>&1 <<'PY' || rc=$?
import json, signal, subprocess, sys
c = json.load(open(sys.argv[1]))
argv = c["argv"]
i = argv.index("/usr/bin/env")  # first guest process: install the filter, then exec env -i ...
argv = argv[:i] + ["/opt/burrow-tests/sigsys-sim"] + argv[i:]
# ART blocks these in every app thread and ProcessBuilder children inherit the mask.
art = lambda: signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGPIPE, signal.SIGQUIT, signal.SIGUSR1})
r = subprocess.run(argv, env=c["env"], stderr=subprocess.STDOUT, timeout=600, preexec_fn=art)
sys.exit(r.returncode)
PY
  local verdict=PASS
  if [ "$rc" -ne 0 ] || grep -q "KILLED BY SIGSYS" "$log"; then verdict=FAIL; fail=1; fi
  printf '%-5s %-14s %-7s %-5s exit %-3s %s\n' "$verdict" "$name" "$strategy" "$ident" "$rc" "$(grep -E '^summary|^Linux|accept-|signal-race|"op"|ALL|exec ok|^PRETTY' "$log" | head -6 | tr '\n' ' ' | cut -c1-200)"
}

run hello          Direct root /bin/bash -lc 'uname -a; cat /etc/os-release'
run exec-probe     Direct root /opt/burrow-tests/exec-probe
run exec-probe     Memfd  root /opt/burrow-tests/exec-probe
run sigsys-probe   Direct root /opt/burrow-tests/sigsys-probe
run sigsys-probe   Direct user /opt/burrow-tests/sigsys-probe
run burrow-bench   Direct root /opt/burrow-tests/burrow-bench --iterations 5000
run burrow-bench   Memfd  root /opt/burrow-tests/burrow-bench --iterations 5000
[ "$fail" -eq 0 ] && echo "proot-hello-sim: PASS" || { echo "proot-hello-sim: FAIL (logs in $b)"; exit 1; }
