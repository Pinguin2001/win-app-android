#!/usr/bin/env bash
# Desktop simulation of the M3 device path (SPEC §11 M3, §6.3) on x86_64 Linux. The full image
# (with burrow-guest) runs Plasma under proot as the app starts it: ProotSpec JSON → proot,
# guest user uid 1000 (--change-id), the Android-equivalent seccomp filter, the ART signal mask,
# fake /proc files, and the app-private run directory as /run. It connects to burrow-devhost.
# Checks: the agent's SessionReady, the panel drawn, a launcher click opening Kickoff, a freeze
# and thaw of the session (SPEC §6.13), and a logout through RequestStop. Prints the cold-start phases: proot start → KWin's first frame →
# SessionReady → panel. Fails if any guest process dies of SIGSYS.
# Usage: ci/plasma-proot-sim.sh [FULL_AMD64_TARBALL]   (default: the newest under build/)
# Needs what ci/compositor-sim.sh needs (docker to build the image the first time).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
b="$root/build/plasma-proot-sim"
mkdir -p "$b"
W=1920 H=1080
tarball="${1:-$(ls -t "$root"/build/*/rootfs-*-full-amd64.tar.zst 2>/dev/null | head -1 || true)}"
if [ -z "$tarball" ]; then
  deb="$("$root/rootfs/debian/build-guest-deb.sh" --arch amd64 --out "$b")"
  # Burrow's KWin 6.8 (ADR-0010), built once and cached under build/kwin-deb.
  kwin=(); while read -r k; do kwin+=(--deb "$k"); done < <("$root/rootfs/debian/build-kwin-deb.sh")
  "$root/rootfs/build.sh" --arch amd64 --profile full --deb "$deb" "${kwin[@]}" --out "$b"
  tarball="$(ls -t "$b"/rootfs-*-full-amd64.tar.zst | head -1)"
fi
proot="$("$root/ci/build-proot-host.sh" "$b/proot" 2>/dev/null)"
loader="$b/proot/src/loader/loader"
python3 "$root/ci/gen-sigsys-policy.py" emit-c --arch x86_64 --api main > "$b/blocked.h"
cc -O2 -Wall -static -I"$b" -o "$b/sigsys-sim" "$root/tests/sigsys/sigsys-sim.c"
(cd "$root/rust" && cargo build -q --release -p burrow-runtime --example burrow-rt && cargo build -q --release -p burrow-devhost)
rt="$root/rust/target/release/examples/burrow-rt"
devhost="$root/rust/target/release/burrow-devhost"

# The image is extracted once per tarball and extractor (2+ GB); home, run and tmp are fresh
# every run.
files="$b/files"; cache="$b/cache"
stamp="$(cat "$tarball" "$root"/rust/burrow-runtime/src/{extract,image}.rs | sha256sum | cut -c1-16)"
if [ "$(cat "$files/images/.stamp" 2>/dev/null)" != "$stamp" ]; then
  rm -rf "$files/images"; mkdir -p "$files"
  "$rt" install "$tarball" "$files/images" sim >/dev/null
  # Android drops setuid/setgid on app data (Tab S9: /usr/bin/sudo 0555): so does the sim, and
  # sudo has to work from the image's setid.list (patches/proot/0006, ADR-0011).
  find "$files/images/current/rootfs/" -type f -perm /6000 -exec chmod ug-s {} +
  [ -s "$files/images/current/setid.list" ] || { echo "FAIL  no setid.list beside the rootfs"; exit 1; }
  echo "$stamp" > "$files/images/.stamp"
fi
rootfs="$files/images/current/rootfs"
# burrow-guest from this checkout over the image's (agent, session-start, defaults).
deb="$("$root/rootfs/debian/build-guest-deb.sh" --arch amd64 --out "$b")"
dpkg-deb -x "$deb" "$rootfs"
install -m 0555 "$b/sigsys-sim" "$rootfs/opt/burrow-tests/sigsys-sim" 2>/dev/null || {
  mkdir -p "$rootfs/opt/burrow-tests"; install -m 0555 "$b/sigsys-sim" "$rootfs/opt/burrow-tests/sigsys-sim"; }
rm -rf "$files/home" "$files/run" "$files/tmp" "$files/fake-proc" "$cache"
mkdir -p "$cache/proot-tmp" "$files/home" "$files/run/shm" "$files/tmp" "$files/fake-proc"
xdg="$files/run/user/1000"; mkdir -p "$xdg/burrow"; chmod 0700 "$xdg"
"$rt" fake-proc "$files/fake-proc" 900 >/dev/null &   # refreshed every 2 s, as the app does
fp_pid=$!
for _ in $(seq 50); do [ -s "$files/fake-proc/stat" ] && break; sleep 0.1; done

ctl="$b/ctl"
"$devhost" --socket "$xdg/burrow-0" --control "$ctl" --agent "$xdg/burrow/control.sock" \
  --size ${W}x$H --scale 1 2> "$b/devhost.log" &
host_pid=$!
guest_pid=
cleanup() { kill $host_pid $fp_pid ${guest_pid:-} 2>/dev/null || true; }
trap cleanup EXIT
for _ in $(seq 50); do [ -S "$ctl" ] && break; sleep 0.1; done
cmd() { python3 -c 'import socket,sys
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1]); s.sendall((sys.argv[2] + "\n").encode())
print(s.makefile().readline().strip())' "$ctl" "$1"; }
agent() { cmd agent | tr ' ' '\n' | sed -n "s/^$1=//p"; }
stat() { cmd stats | tr ' ' '\n' | sed -n "s/^$1=//p"; }
png_stats() { python3 -I "$root/ci/png-stats.py" "$@"; }
ms() { echo $(( ($(date +%s%N) - t0) / 1000000 )); }
fail() { echo "FAIL  $*"; echo "--- session (tail)"; grep -v '^$' "$b/session.log" | tail -40; exit 1; }

# The session exactly as BurrowRuntime starts it (Appendix D environment).
python3 - "$b/spec.json" "$proot" "$loader" "$files" "$cache" "$(nproc)" <<'PY'
import json, sys
out, proot, loader, files, cache, ncpu = sys.argv[1:]
json.dump({
    "proot": proot, "loader": loader, "prootTmp": f"{cache}/proot-tmp",
    "rootfs": f"{files}/images/current/rootfs", "home": f"{files}/home",
    "runDir": f"{files}/run", "tmpDir": f"{files}/tmp", "fakeProc": f"{files}/fake-proc",
    "identity": {"User": {"uid": 1000, "gid": 1000}}, "execStrategy": "Direct", "sigsysLog": True,
    "env": {
        "XDG_RUNTIME_DIR": "/run/user/1000", "WAYLAND_DISPLAY": "burrow-0",
        "BURROW_CONTROL": "/run/user/1000/burrow/control.sock", "BURROW_SHELL": "desktop",
        "LANG": "en_US.UTF-8", "TZ": "UTC", "LP_NUM_THREADS": ncpu,
        # A German keyboard attached (DesktopSession.guestEnv).
        "BURROW_XKB_LAYOUT": "de", "BURROW_XKB_VARIANT": "",
        # What the app asks for on an Adreno with KGSL (ADR-0014); with no KGSL here,
        # session-start must fall back to S and say why.
        "BURROW_GPU_TIER": "G1",
    },
    "command": ["/usr/lib/burrow/session-start", "desktop"],
}, open(out, "w"))
PY
"$rt" proot-cmd "$b/spec.json" > "$b/session.cmd.json"
t0=$(date +%s%N)
python3 - "$b/session.cmd.json" > "$b/session.log" 2>&1 <<'PY' &
import json, os, signal, subprocess, sys
c = json.load(open(sys.argv[1]))
argv = c["argv"]; i = argv.index("/usr/bin/env")
if os.environ.get("BURROW_SIM_NO_FILTER") != "1":
    argv = argv[:i] + ["/opt/burrow-tests/sigsys-sim"] + argv[i:]
art = lambda: signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGPIPE, signal.SIGQUIT, signal.SIGUSR1})
subprocess.run(argv, env=c["env"], stderr=subprocess.STDOUT, preexec_fn=art)
PY
guest_pid=$!

first=""; ready=""
for _ in $(seq 1800); do
  [ -z "$first" ] && [ "$(stat frames)" -gt 0 ] && first=$(ms)
  [ "$(agent ready_ms)" != "-" ] && { ready=$(ms); break; }
  kill -0 $guest_pid 2>/dev/null || fail "session exited before SessionReady"
  sleep 0.1
done
[ -n "$ready" ] || fail "no SessionReady within 180 s ($(cmd agent))"
echo "PASS  SessionReady at $ready ms (KWin's first frame at ${first:-?} ms; agent: $(agent ready_ms) ms)"
tierline=$(grep -m1 "burrow-session: graphics" "$b/session.log" || true)
case "$tierline" in
  *"graphics S (G1 not available: "*) echo "PASS  graphics: G1 asked, no KGSL here, fell back (${tierline#*: })" ;;
  *) fail "graphics: expected a fallback from G1 to S, got '${tierline:-no line}'" ;;
esac

panel="0 0"; panel_ms=""
for _ in $(seq 240); do
  cmd "screenshot $b/desktop.png" >/dev/null
  panel="$(png_stats edge "$b/desktop.png" 200 $((H-120)) $((W-200)) $((H-1)))"
  python3 -c "import sys; sys.exit(0 if float(sys.argv[1]) > 0.8 else 1)" $panel && { panel_ms=$(ms); break; }
  sleep 0.5
done
[ -n "$panel_ms" ] || fail "no panel within 120 s of SessionReady (edge: $panel)"
echo "PASS  panel at $panel_ms ms (edge $(echo $panel | cut -d' ' -f1) at y=$(echo $panel | cut -d' ' -f2))"
echo "      cold start: proot start → KWin first frame ${first:-?} ms → SessionReady $ready ms → panel $panel_ms ms"
sleep 2; cmd "screenshot $b/desktop.png" >/dev/null

cmd "motion $((W/2)) $((H/2))" >/dev/null; sleep 0.3
cmd "motion 34 $((H-32))" >/dev/null; sleep 0.5
cmd "button 272 1" >/dev/null; sleep 0.1; cmd "button 272 0" >/dev/null
changed=0
for _ in $(seq 40); do
  sleep 0.5
  cmd "screenshot $b/launcher.png" >/dev/null
  changed="$(png_stats diff "$b/desktop.png" "$b/launcher.png" 8 $((H-560)) 660 $((H-60)))"
  python3 -c "import sys; sys.exit(0 if $changed > 0.3 else 1)" && break
done
python3 -c "import sys; sys.exit(0 if $changed > 0.3 else 1)" || fail "launcher did not open ($changed of its region changed)"
echo "PASS  launcher opened ($changed of its region changed; $b/launcher.png)"

# A hidden session is frozen and thawed (SPEC §6.13): proot and every guest process stop and
# use no CPU; afterwards the desktop answers clicks and logs out.
proot_pid="$(pgrep -P $guest_pid | head -1)"
# The processes under proot: count, CPU ticks (utime + stime), how many are not stopped.
cpu_ticks() {
  python3 - "$proot_pid" <<'PY'
import os, sys
root = int(sys.argv[1]); kids = {}
for d in os.listdir("/proc"):
    if not d.isdigit(): continue
    try: st = open(f"/proc/{d}/stat").read()
    except OSError: continue
    f = st[st.rfind(")") + 2:].split()
    kids.setdefault(int(f[1]), []).append((int(d), f[0], int(f[11]) + int(f[12])))
todo, n, ticks, running = [root], 0, 0, 0
while todo:
    for pid, state, t in kids.get(todo.pop(), []):
        n += 1; ticks += t; running += state not in "tT"; todo.append(pid)
print(n, ticks, running)
PY
}
frozen="$("$rt" freeze "$proot_pid")" || fail "freeze"
sleep 0.5; read -r n t1 running < <(cpu_ticks); sleep 3; read -r _ t2 _ < <(cpu_ticks)
[ "$running" = 0 ] || fail "frozen: $running of $n guest processes still running"
[ "$t1" = "$t2" ] || fail "frozen: guest CPU ticks went from $t1 to $t2"
"$rt" thaw "$proot_pid" >/dev/null || fail "thaw"
sleep 1; read -r n2 _ running2 < <(cpu_ticks)
cmd "screenshot $b/thawed.png" >/dev/null
cmd "motion 34 $((H-32))" >/dev/null; sleep 0.3
cmd "button 272 1" >/dev/null; sleep 0.1; cmd "button 272 0" >/dev/null
changed=0
for _ in $(seq 40); do
  sleep 0.5; cmd "screenshot $b/after-thaw.png" >/dev/null
  changed="$(png_stats diff "$b/thawed.png" "$b/after-thaw.png" 8 $((H-560)) 660 $((H-60)))"
  python3 -c "import sys; sys.exit(0 if $changed > 0.3 else 1)" && break
done
python3 -c "import sys; sys.exit(0 if $changed > 0.3 else 1)" || fail "no reaction to a click after the thaw ($changed changed)"
echo "PASS  freeze: $frozen guest processes stopped, 0 CPU ticks in 3 s; thaw: $n2 running again, the launcher toggles"

cmd agent-stop >/dev/null
for _ in $(seq 100); do [ "$(agent exited)" != "-" ] && break; sleep 0.2; done
[ "$(agent exited)" != "-" ] || fail "no SessionExited within 20 s of RequestStop"
echo "PASS  logout: SessionExited $(agent exited)"
kxkbrc="$(find "$files/home" -path '*/.config/kxkbrc' | head -1)"
grep -qx "LayoutList=de" "$kxkbrc" 2>/dev/null && grep -qx "Use=true" "$kxkbrc" \
  || fail "kxkbrc has not the host's layout: $(cat "$kxkbrc" 2>/dev/null | tr '\n' ' ')"
echo "PASS  keyboard: Plasma's kxkbrc has the host layout (de)"
for _ in $(seq 100); do kill -0 $guest_pid 2>/dev/null || break; sleep 0.1; done
kill -0 $guest_pid 2>/dev/null && fail "proot still running 10 s after SessionExited"
grep -q "KILLED BY SIGSYS" "$b/session.log" && fail "a guest process died of SIGSYS"
echo "      SIGSYS first occurrences: $(grep -c 'sigsys' "$b/session.log" || true) log lines"

# sudo as the session user: proot's fake_id0 makes an exec of a file in the image's setid.list
# pretend root (files then look root-owned, as sudo checks).
sudo_out="$(python3 - "$b/session.cmd.json" 2>&1 <<'PY'
import json, subprocess, sys
c = json.load(open(sys.argv[1]))
argv = c["argv"]; i = argv.index("/usr/bin/env")
cmd = "sudo -n id -u && sudo -n -u user id -u && sudo -n test -O /etc/sudo.conf && echo sudo-ok"
argv = argv[:i] + ["/opt/burrow-tests/sigsys-sim", "/bin/sh", "-c", cmd]
print(subprocess.run(argv, env=c["env"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True).stdout)
PY
)"
echo "$sudo_out" | grep -q "^sudo-ok" || fail "sudo as user: $(echo "$sudo_out" | grep -v burrow-sigsys | tr '\n' ' ')"
# (The desktop's hostname is not in the image's /etc/hosts; Android's is "localhost".)
ids="$(echo "$sudo_out" | grep -v 'sigsys\|unable to resolve host' | head -2 | tr '\n' ' ')"
[ "$ids" = "0 1000 " ] || fail "sudo ids: $(echo "$sudo_out" | grep -v burrow-sigsys | tr '\n' ' ')"
echo "$sudo_out" | grep -v 'burrow-sigsys\|sigsys-sim\|unable to resolve host\|^0$\|^1000$\|^sudo-ok$' | grep . \
  && fail "sudo printed warnings (above)"
echo "PASS  sudo: root as fake root (from setid.list, with the bits dropped as on Android), -u user works"
echo "plasma-proot-sim: PASS"
