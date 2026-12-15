#!/usr/bin/env bash
# Start a nested Plasma session (KWin on a headless sway host + plasmashell) from /rfs/<distro>
# and measure time and CPU until the session goes quiet. Runs inside burrow-bake-runner.
# Usage: [WORKLOAD=plasma|apps] session.sh <debian|alpine|arch> <native|proot|strace> [measured runs, default 3]
#   plasma (default): nested kwin_wayland + plasmashell.
#   apps: konsole + dolphin + kate straight on the host compositor, no KWin. KWin >= 6.8 has no
#         software compositor, so this is the workload every base can run without a GPU.
# One unmeasured warm-up run comes first (it builds the per-user caches a real image ships prebuilt).
set -u
d=$1 mode=$2 n=${3:-3}
R=/rfs/$d
export XDG_RUNTIME_DIR=/tmp/xdg; mkdir -p -m 0700 $XDG_RUNTIME_DIR
printf 'output HEADLESS-1 resolution 1920x1200 scale 1\ndefault_border none\nfor_window [title=".*"] fullscreen enable\n' > /tmp/sway.cfg
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway -c /tmp/sway.cfg >/tmp/sway.log 2>&1 &
for i in $(seq 50); do ls $XDG_RUNTIME_DIR/wayland-? >/dev/null 2>&1 && break; sleep 0.2; done
host=$(basename "$(ls $XDG_RUNTIME_DIR/wayland-? | head -1)")

if [ "$mode" != proot ]; then
  mount --rbind /dev $R/dev && mount --bind /proc $R/proc && mount --bind /sys $R/sys && mount --bind /tmp $R/tmp
fi
# A killed session leaves QLockFiles (e.g. KUserFeedback's) whose PID a new session can reuse;
# QLockFile then waits forever. Burrow's session-start must clear them the same way (M3).
inner='mkdir -p "$HOME"; rm -f "$HOME"/.local/state/*.lock; exec dbus-run-session -- sh -c "kwin_wayland --socket kwin-0 --no-lockscreen >/tmp/kwin.log 2>&1 &
  i=0; while [ ! -S /tmp/xdg/kwin-0 ] && [ \$i -lt 600 ]; do sleep 0.1; i=\$((i+1)); done
  touch /tmp/marker.plasma; WAYLAND_DISPLAY=kwin-0 QT_QPA_PLATFORM=wayland exec plasmashell >/tmp/plasma.log 2>&1"'
if [ "${WORKLOAD:-plasma}" = apps ]; then
  inner='mkdir -p "$HOME"; rm -f "$HOME"/.local/state/*.lock; exec dbus-run-session -- sh -c "touch /tmp/marker.plasma; export QT_QPA_PLATFORM=wayland; konsole & dolphin & kate & wait"'
fi
genv=(env -i HOME=/root/bake USER=root XDG_RUNTIME_DIR=/tmp/xdg WAYLAND_DISPLAY=$host
      PATH=/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin LANG=C.UTF-8 XDG_SESSION_TYPE=wayland
      XDG_CURRENT_DESKTOP=KDE QT_QUICK_BACKEND=software QT_FORCE_STDERR_LOGGING=1)
# KWIN_GL=llvmpipe|zink: OpenGL compositing on the Burrow-patched KWin (patches/kwin), surfaceless
# EGL + shm readback, the way it runs in the app. Unset: QPainter, which only KWin <= 6.7 has.
case "${KWIN_GL:-}" in
  "") genv+=(KWIN_COMPOSE=Q) ;;
  llvmpipe) genv+=(BURROW_KWIN_SURFACELESS=1 GALLIUM_DRIVER=llvmpipe) ;;
  zink) genv+=(BURROW_KWIN_SURFACELESS=1 GALLIUM_DRIVER=zink LIBGL_ALWAYS_SOFTWARE=1) ;;  # the latter lets Zink use lavapipe (CPU)
  *) echo "bad KWIN_GL $KWIN_GL"; exit 2 ;;
esac
[ -n "${KWIN_GL:-}" ] && genv+=("QT_LOGGING_RULES=kwin_wayland_backend.info=true")  # logs the GL device used
tag=${WORKLOAD:-plasma}${KWIN_GL:+-gl-$KWIN_GL}
case $mode in
  native) cmd=("${genv[@]}" chroot $R /bin/sh -c "$inner") ;;
  proot)  cmd=("${genv[@]}" /opt/proot --kill-on-exit --sysvipc -0 -r $R -b /dev -b /proc -b /sys -b /tmp /bin/sh -c "$inner") ;;
  strace) cmd=("${genv[@]}" strace -f -qq -c -o /tmp/strace.txt -e trace=%file,readlink,readlinkat chroot $R /bin/sh -c "$inner") ;;
  *) echo "bad mode $mode"; exit 2 ;;
esac

echo "# $d $mode $tag, kwin $(ls $R/usr/bin/kwin_wayland >/dev/null 2>&1 && echo present), host $host"
if [ "$mode" = strace ]; then
  # Warm-up natively, then one traced run with a fixed window (strace slows everything down).
  python3 /opt/bake/measure.py --root $R --timeout 120 -- "${genv[@]}" chroot $R /bin/sh -c "$inner" >/dev/null
  python3 /opt/bake/measure.py --root $R --fixed 90 --sigint-first -- "${cmd[@]}"
  # strace writes its -c summary only after detaching from every tracee.
  for i in $(seq 120); do [ -s /tmp/strace.txt ] && ! pgrep -x strace >/dev/null && break; sleep 0.5; done
  echo "## path syscalls during startup (strace -c, %file + readlink*)"; cat /tmp/strace.txt
  exit 0
fi
python3 /opt/bake/measure.py --root $R --timeout 180 --label warmup -- "${cmd[@]}"
for r in $(seq "$n"); do
  shot=""; [ "$r" = "$n" ] && shot="--shot /results/shot-$d-$mode-$tag.png --host $host"
  python3 /opt/bake/measure.py --root $R --timeout 180 --label run$r $shot -- "${cmd[@]}"
done
echo "## plasma.log tail"; tail -5 /tmp/plasma.log
[ -n "${KWIN_GL:-}" ] && { echo "## kwin.log (compositing)"; grep -iE "surfaceless|readback|OpenGL|compositor|renderer|quit|crit|fail|error" /tmp/kwin.log | grep -viE "cursor|pipewire|real time" | head -20; }
