#!/usr/bin/env bash
# Steady-state compositing cost: nested KWin with one Konsole window (default size) that scrolls without
# pause (`ls -lR /usr` in a loop), on a headless sway host (no linux-dmabuf). Reports KWin's own
# CPU time over a 10 s window, plus the host's, after 5 s of warm-up. Native chroot, inside the
# bake-off runner (or burrow-kwin-test for the patched KWin).
# Usage: [KWIN_GL=llvmpipe|zink] steady.sh <debian|alpine|arch> [repeats, default 3]
set -u
d=$1 n=${2:-3}; R=/rfs/$d
mount --rbind /dev $R/dev && mount --bind /proc $R/proc && mount --bind /sys $R/sys && mount --bind /tmp $R/tmp
export XDG_RUNTIME_DIR=/tmp/xdg; mkdir -p -m 0700 $XDG_RUNTIME_DIR
case "${KWIN_GL:-}" in  # same switch as session.sh
  "") kenv=(KWIN_COMPOSE=Q) ;;
  llvmpipe) kenv=(BURROW_KWIN_SURFACELESS=1 GALLIUM_DRIVER=llvmpipe) ;;
  zink) kenv=(BURROW_KWIN_SURFACELESS=1 GALLIUM_DRIVER=zink LIBGL_ALWAYS_SOFTWARE=1) ;;
esac
kenv+=(${STEADY_ENV:-})  # extra env for experiments, e.g. "LP_NUM_THREADS=1"
cpu() { awk '{print $14 + $15}' /proc/$1/stat; }   # utime + stime, clock ticks
hz=$(getconf CLK_TCK)
printf 'output HEADLESS-1 resolution 1920x1200 scale %s\ndefault_border none\nfor_window [title=".*"] fullscreen enable\n' "${STEADY_SCALE:-1}" > /tmp/sway.cfg
for r in $(seq "$n"); do
  WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway -c /tmp/sway.cfg >/tmp/sway.log 2>&1 & sp=$!
  for i in $(seq 50); do ls $XDG_RUNTIME_DIR/wayland-? >/dev/null 2>&1 && break; sleep 0.2; done
  host=$(basename "$(ls $XDG_RUNTIME_DIR/wayland-? | head -1)")
  rm -rf /rfs/$d/root/bake; rm -f $XDG_RUNTIME_DIR/kwin-0
  env -i HOME=/root/bake XDG_RUNTIME_DIR=/tmp/xdg WAYLAND_DISPLAY=$host PATH=/usr/bin:/bin:/usr/sbin:/sbin LANG=C.UTF-8 \
    QT_QUICK_BACKEND=software "${kenv[@]}" chroot $R dbus-run-session -- sh -c \
    'mkdir -p $HOME; kwin_wayland --socket kwin-0 --no-lockscreen >/tmp/kwin-steady.log 2>&1 &
     while [ ! -S /tmp/xdg/kwin-0 ]; do sleep 0.1; done; sleep 2
     WAYLAND_DISPLAY=kwin-0 QT_QPA_PLATFORM=wayland exec konsole --hide-menubar -e sh -c "while :; do ls -lR /usr; done"' \
    >/dev/null 2>&1 &
  for i in $(seq 100); do kp=$(pgrep -x kwin_wayland) && [ -n "$kp" ] && break; sleep 0.1; done
  sleep 5
  k0=$(cpu $kp); s0=$(cpu $sp); t0=$(date +%s.%N)
  sleep 10
  k1=$(cpu $kp); s1=$(cpu $sp); t1=$(date +%s.%N)
  WAYLAND_DISPLAY=$host grim /results/steady-$d${KWIN_GL:+-gl-$KWIN_GL}.png 2>/dev/null
  python3 -c "import json; w=$t1-$t0; print(json.dumps({'run': $r, 'kwin_cpu_pct': round(100*($k1-$k0)/$hz/w,1), 'host_cpu_pct': round(100*($s1-$s0)/$hz/w,1)}))"
  pkill -x konsole; pkill -x kwin_wayland; kill $sp 2>/dev/null; sleep 1
  for p in /proc/[0-9]*; do [ "$(readlink $p/root)" = "$R" ] && kill -9 ${p#/proc/} 2>/dev/null; done
  wait 2>/dev/null; rm -f $XDG_RUNTIME_DIR/wayland-* $XDG_RUNTIME_DIR/sway-ipc.*
done
