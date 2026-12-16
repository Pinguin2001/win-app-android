#!/usr/bin/env bash
# Desktop simulation of the M2 device path (SPEC §11 M2) on x86_64 Linux: the test rootfs'
# Wayland clients run under proot exactly as the app starts them (ProotSpec JSON → proot, the
# Android-equivalent seccomp filter, the ART signal mask) and connect to the host compositor
# (burrow-devhost) through `/run/wayland-0`, the app-private run directory bound into the guest.
#  1. weston-simple-shm renders and animates (screenshot through the control socket);
#  2. foot receives typed text and writes it to /tmp in the guest: evdev keys a b y Enter
#     give "abz" once the host switched to the German layout (QWERTZ, SPEC §6.8);
#  3. foot's cursor (DMZ-White from the test rootfs) reaches the host as an image;
#  4. burrow-subsurfaces gives three layers (background, animation, overlay) and animates.
# Exits non-zero if either fails or a process dies of SIGSYS.
# Needs what ci/proot-hello-sim.sh needs (docker for the test rootfs) plus libxkbcommon-dev.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
b="$root/build/compositor-sim"
mkdir -p "$b"
proot="$("$root/ci/build-proot-host.sh" "$b/proot" 2>/dev/null)"
loader="$b/proot/src/loader/loader"
python3 "$root/ci/gen-sigsys-policy.py" emit-c --arch x86_64 --api main > "$b/blocked.h"
cc -O2 -Wall -static -I"$b" -o "$b/sigsys-sim" "$root/tests/sigsys/sigsys-sim.c"
[ -s "$b/test-rootfs-amd64.tar.zst" ] || "$root/rootfs/build-test.sh" --arch amd64 --out "$b" >/dev/null
(cd "$root/rust" && cargo build -q --release -p burrow-runtime --example burrow-rt && cargo build -q --release -p burrow-devhost)
rt="$root/rust/target/release/examples/burrow-rt"
devhost="$root/rust/target/release/burrow-devhost"

files="$b/files"; cache="$b/cache"
rm -rf "$files" "$cache"; mkdir -p "$files" "$cache/proot-tmp" "$files/home" "$files/run/shm" "$files/tmp"
"$rt" install "$b/test-rootfs-amd64.tar.zst" "$files/images" sim >/dev/null
install -m 0555 "$b/sigsys-sim" "$files/images/sim/rootfs/opt/burrow-tests/sigsys-sim"

ctl="$b/ctl"
"$devhost" --socket "$files/run/wayland-0" --control "$ctl" --size 1280x800 --scale 1.5 2> "$b/devhost.log" &
host_pid=$!
trap 'kill $host_pid 2>/dev/null || true' EXIT
for _ in $(seq 50); do [ -S "$ctl" ] && break; sleep 0.1; done
cmd() { python3 -c 'import socket,sys
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1]); s.sendall((sys.argv[2] + "\n").encode())
print(s.makefile().readline().strip())' "$ctl" "$1"; }
stat() { cmd stats | tr ' ' '\n' | sed -n "s/^$1=//p"; }
at_least() { [ "$(stat "$1")" -ge "$2" ]; }

# Starts one guest command the way ProotRuntime does, in the background, for at most $1 s.
guest() { # timeout name command...
  local timeout="$1" name="$2"; shift 2
  python3 - "$b/spec.json" "$proot" "$loader" "$files" "$cache" "$@" <<'PY'
import json, sys
out, proot, loader, files, cache, *cmd = sys.argv[1:]
json.dump({
    "proot": proot, "loader": loader, "prootTmp": f"{cache}/proot-tmp",
    "rootfs": f"{files}/images/current/rootfs", "home": f"{files}/home",
    "runDir": f"{files}/run", "tmpDir": f"{files}/tmp", "identity": "FakeRoot",
    "execStrategy": "Direct", "sigsysLog": True, "command": cmd,
    "env": {"WAYLAND_DISPLAY": "/run/wayland-0", "XDG_RUNTIME_DIR": "/run"},
}, open(out, "w"))
PY
  "$rt" proot-cmd "$b/spec.json" > "$b/$name.cmd.json"
  python3 - "$b/$name.cmd.json" "$timeout" > "$b/$name.log" 2>&1 <<'PY' &
import json, signal, subprocess, sys
c = json.load(open(sys.argv[1]))
argv = c["argv"]
i = argv.index("/usr/bin/env")
import os
if os.environ.get("BURROW_SIM_PROOT_VERBOSE"):
    c["env"]["PROOT_VERBOSE"] = os.environ["BURROW_SIM_PROOT_VERBOSE"]
if os.environ.get("BURROW_SIM_NO_FILTER") != "1":
    argv = argv[:i] + ["/opt/burrow-tests/sigsys-sim"] + argv[i:]
art = lambda: signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGPIPE, signal.SIGQUIT, signal.SIGUSR1})
try:
    subprocess.run(argv, env=c["env"], stderr=subprocess.STDOUT, timeout=float(sys.argv[2]), preexec_fn=art)
except subprocess.TimeoutExpired:
    pass
PY
  guest_pid=$!
}
wait_for() { # seconds description condition...
  local t="$1" what="$2"; shift 2
  for _ in $(seq $((t * 10))); do "$@" && return 0; sleep 0.1; done
  echo "timed out: $what"; return 1
}
fail=0
verdict() { if [ "$1" = ok ] && ! grep -q "KILLED BY SIGSYS" "$b/$2.log"; then echo "PASS  $2 $3"; else echo "FAIL  $2 $3 (log: $b/$2.log)"; fail=1; fi; }

# 1. weston-simple-shm
guest 6 weston-simple-shm weston-simple-shm
r=fail; f0=0
if wait_for 20 "first frames" at_least frames 30; then
  f0="$(stat frames)"; sleep 1; f1="$(stat frames)"
  cmd "screenshot $b/weston-simple-shm.png" >/dev/null
  [ "$f1" -gt "$f0" ] && r=ok
fi
verdict "$r" weston-simple-shm "(frames ${f0:-0} → ${f1:-0} in 1 s, screenshot $b/weston-simple-shm.png)"
wait "$guest_pid" || true
f_before="$(stat layer_updates)"

# 2. foot with typed input
rm -f "$files/tmp/typed"
guest 25 foot foot -o font=monospace:size=12 sh -c 'read x; printf %s "$x" > /tmp/typed; sleep 2'
r=fail; cursor_ok=fail; cursor_desc=""
cursor_is_image() { cmd cursor | grep -q '^ok image'; }
if wait_for 20 "foot mapped" at_least toplevels 1 && wait_for 10 "foot drew" at_least layer_updates $((f_before + 1)); then
  sleep 1
  # 3. The pointer over foot: foot loads its cursor theme and sets a cursor surface.
  cmd "motion 400 300" >/dev/null
  wait_for 5 "cursor image" cursor_is_image && cursor_ok=ok
  cursor_desc="$(cmd cursor)"
  cmd "layout de" >/dev/null
  for k in 30 48 21 28; do cmd "key $k 1" >/dev/null; cmd "key $k 0" >/dev/null; done
  wait_for 10 "typed text" test -s "$files/tmp/typed" && [ "$(cat "$files/tmp/typed")" = abz ] && r=ok
  cmd "screenshot $b/foot.png" >/dev/null || true
fi
verdict "$r" foot "(typed with de layout: '$(cat "$files/tmp/typed" 2>/dev/null)', screenshot $b/foot.png)"
verdict "$cursor_ok" foot "cursor (${cursor_desc#ok })"
wait "$guest_pid" || true

# 4. burrow-subsurfaces
guest 6 burrow-subsurfaces burrow-subsurfaces
r=fail; nl=0
for _ in $(seq 200); do nl=$(($(cmd layers | wc -w) - 1)); [ "$nl" -ge 3 ] && break; sleep 0.1; done
u0="$(stat layer_updates)"; sleep 1; u1="$(stat layer_updates)"
[ "$nl" -eq 3 ] && [ "$u1" -gt "$((u0 + 20))" ] && r=ok
cmd "screenshot $b/burrow-subsurfaces.png" >/dev/null || true
verdict "$r" burrow-subsurfaces "($nl layers: $(cmd layers | cut -d' ' -f2-); $((u1 - u0)) updates in 1 s)"
wait "$guest_pid" || true
cmd quit >/dev/null || true
wait "$host_pid" || true
[ "$fail" -eq 0 ] && echo "compositor-sim: PASS" || { echo "compositor-sim: FAIL (logs in $b)"; exit 1; }
