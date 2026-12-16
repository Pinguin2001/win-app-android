#!/usr/bin/env bash
# Devhost integration test, SPEC §10.2 steps 1–4 (M3), on x86_64 Linux:
#  1. burrow-devhost headless at 1920x1080 with the agent control socket;
#  2. the full image (pinned testing snapshot, amd64, burrow-guest installed) runs
#     /usr/lib/burrow/session-start in a container: Plasma nested on the devhost socket;
#  3. burrow-agent reports SessionReady (plasmashell on the session bus);
#  4. the panel's border is visible, and a click on the launcher opens it (pixel diff);
#  then the agent logs the session out (RequestStop) and reports SessionExited.
# Needs docker (and what rootfs/build.sh needs to build the image the first time).
# Usage: ci/devhost-plasma-test.sh [IMAGE_TARBALL]   (default: built into build/plasma-test)
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
b="$root/build/plasma-test"; mkdir -p "$b"
W=1920 H=1080
img=burrow-plasma-test

tarball="${1:-}"
if [ -z "$tarball" ]; then
  deb="$("$root/rootfs/debian/build-guest-deb.sh" --arch amd64 --out "$b")"
  if ! ls "$b"/rootfs-*-full-amd64.tar.zst >/dev/null 2>&1; then
    # Burrow's KWin 6.8 (ADR-0010), built once and cached under build/kwin-deb.
    kwin=(); while read -r k; do kwin+=(--deb "$k"); done < <("$root/rootfs/debian/build-kwin-deb.sh")
    "$root/rootfs/build.sh" --arch amd64 --profile full --deb "$deb" "${kwin[@]}" --out "$b"
  fi
  tarball="$(ls -t "$b"/rootfs-*-full-amd64.tar.zst | head -1)"
fi
# Re-import when the tarball changed. The current burrow-guest is layered on top, so an image
# built before an agent change still tests the agent of this checkout.
deb="${deb:-$("$root/rootfs/debian/build-guest-deb.sh" --arch amd64 --out "$b")}"
tag="$(cat "$tarball" "$deb" | sha256sum | cut -c1-12)"
if ! docker image inspect "$img:$tag" >/dev/null 2>&1; then
  zstd -dc "$tarball" | docker import - "$img:base" >/dev/null
  ctx="$b/ctx"; rm -rf "$ctx"; mkdir -p "$ctx"; cp "$deb" "$ctx/burrow-guest.deb"
  printf 'FROM %s\nCOPY burrow-guest.deb /tmp/\nRUN dpkg -i /tmp/burrow-guest.deb && rm /tmp/burrow-guest.deb\n' "$img:base" \
    | docker build -q -t "$img:$tag" -f - "$ctx" >/dev/null
fi

(cd "$root/rust" && cargo build -q --release -p burrow-devhost)
devhost="$root/rust/target/release/burrow-devhost"
xdg="$b/xdg"; rm -rf "$xdg"; mkdir -p "$xdg/burrow"; chmod 0700 "$xdg"
ctl="$b/ctl"
"$devhost" --socket "$xdg/burrow-0" --control "$ctl" --agent "$xdg/burrow/control.sock" \
  --size ${W}x$H --scale 1 2> "$b/devhost.log" &
host_pid=$!
container=burrow-plasma-test-$$
cleanup() { docker rm -f "$container" >/dev/null 2>&1 || true; kill $host_pid 2>/dev/null || true; }
trap cleanup EXIT
for _ in $(seq 50); do [ -S "$ctl" ] && break; sleep 0.1; done

cmd() { python3 -c 'import socket,sys
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1]); s.sendall((sys.argv[2] + "\n").encode())
print(s.makefile().readline().strip())' "$ctl" "$1"; }
agent() { cmd agent | tr ' ' '\n' | sed -n "s/^$1=//p"; }
fail() { echo "FAIL  $*"; echo "--- devhost.log"; tail -20 "$b/devhost.log"; echo "--- session"; docker logs "$container" 2>&1 | grep -v systemd1 | tail -30; exit 1; }

# Step 2. Root in the container keeps the bind-mounted runtime dir usable whatever the host
# uid; CAP_SYS_NICE because kwin_wayland carries that file capability (an exec without it in
# the bounding set fails; under proot on Android, file capabilities are not kept at all).
start=$(date +%s)
docker run -d --name "$container" --cap-add SYS_NICE \
  -v "$xdg:/run/user/0" -e XDG_RUNTIME_DIR=/run/user/0 -e WAYLAND_DISPLAY=burrow-0 \
  -e BURROW_CONTROL=/run/user/0/burrow/control.sock -e HOME=/root -e USER=root \
  -e LANG=C.UTF-8 -e PATH=/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin \
  "$img:$tag" /usr/lib/burrow/session-start desktop >/dev/null

# Step 3.
for _ in $(seq 360); do
  [ "$(agent ready_ms)" != "-" ] && break
  [ "$(agent exited)" != "-" ] && fail "session exited with $(agent exited) before SessionReady"
  sleep 0.5
done
ready="$(agent ready_ms)"
[ "$ready" != "-" ] || fail "no SessionReady within 180 s ($(cmd agent))"
echo "PASS  SessionReady after $ready ms (agent $(agent version); $(( $(date +%s) - start )) s wall)"

# Step 4. Give plasmashell a moment to paint the panel after registering on the bus.
png_stats() { python3 -I "$root/ci/png-stats.py" "$@"; }
# The panel (Breeze, bottom edge; floating and translucent by default) has a sharp horizontal
# border across nearly the whole width. The wallpaper is a smooth gradient: its strongest row
# edge covers a few percent of the columns (0.06 on the default wallpaper), the panel's 1.0.
panel_ok() { python3 -c "import sys; sys.exit(0 if float(sys.argv[1]) > 0.8 else 1)" $1; }
panel="0 0"
for _ in $(seq 120); do
  cmd "screenshot $b/desktop.png" >/dev/null
  panel="$(png_stats edge "$b/desktop.png" 200 $((H-120)) $((W-200)) $((H-1)))"
  panel_ok $panel && break
  sleep 0.5
done
panel_ok $panel || fail "no panel edge in the bottom 120 rows within 60 s (column fraction, row: $panel)"
echo "PASS  panel drawn (edge across $(echo $panel | cut -d' ' -f1) of the width at y=$(echo $panel | cut -d' ' -f2); $(( $(date +%s) - start )) s wall)"
sleep 2; cmd "screenshot $b/desktop.png" >/dev/null   # settled baseline for the click

# Click the launcher (bottom left), moving there first so KWin has the pointer.
cmd "motion $((W/2)) $((H/2))" >/dev/null; sleep 0.3
cmd "motion 34 $((H-32))" >/dev/null; sleep 0.5
cmd "button 272 1" >/dev/null; sleep 0.1; cmd "button 272 0" >/dev/null
changed=0
for _ in $(seq 30); do
  sleep 0.5
  cmd "screenshot $b/launcher.png" >/dev/null
  changed="$(png_stats diff "$b/desktop.png" "$b/launcher.png" 8 $((H-560)) 660 $((H-60)))"
  python3 -c "import sys; sys.exit(0 if $changed > 0.3 else 1)" && break
done
python3 -c "import sys; sys.exit(0 if $changed > 0.3 else 1)" || fail "launcher did not open ($changed of its region changed)"
echo "PASS  launcher opened ($changed of its region changed; $b/launcher.png)"

# Clean stop through the agent.
cmd agent-stop >/dev/null
for _ in $(seq 60); do [ "$(agent exited)" != "-" ] && break; sleep 0.5; done
[ "$(agent exited)" != "-" ] || fail "no SessionExited within 30 s of RequestStop"
echo "PASS  logout: SessionExited $(agent exited)"
echo "devhost-plasma-test: PASS"
