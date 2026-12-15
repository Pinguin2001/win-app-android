#!/usr/bin/env bash
# SPIKE-6 fractional-scale check for one distro's KWin (native chroot, inside burrow-bake-runner).
# Usage: scale.sh <debian|alpine|arch>
set -u
d=$1; R=/rfs/$d
mount --rbind /dev $R/dev && mount --bind /proc $R/proc && mount --bind /sys $R/sys && mount --bind /tmp $R/tmp
export XDG_RUNTIME_DIR=/tmp/xdg; mkdir -p -m 0700 $XDG_RUNTIME_DIR
case "${KWIN_GL:-}" in  # same switch as session.sh
  "") kenv=(KWIN_COMPOSE=Q) ;;
  llvmpipe) kenv=(BURROW_KWIN_SURFACELESS=1 GALLIUM_DRIVER=llvmpipe) ;;
  zink) kenv=(BURROW_KWIN_SURFACELESS=1 GALLIUM_DRIVER=zink LIBGL_ALWAYS_SOFTWARE=1) ;;
esac
for S in 1.5 1.75; do
  echo "##### $d S=$S ${KWIN_GL:+gl=$KWIN_GL}"
  printf "output HEADLESS-1 resolution 2560x1600 scale $S\ndefault_border none\nfor_window [title=\".*\"] fullscreen enable\n" > /tmp/sway.cfg
  WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway -c /tmp/sway.cfg >/dev/null 2>&1 & sp=$!
  for i in $(seq 50); do ls $XDG_RUNTIME_DIR/wayland-? >/dev/null 2>&1 && break; sleep 0.2; done
  host=$(basename "$(ls $XDG_RUNTIME_DIR/wayland-? | head -1)"); export SWAYSOCK=$(ls $XDG_RUNTIME_DIR/sway-ipc.* | head -1)
  rm -f $XDG_RUNTIME_DIR/kwin-0
  env -i HOME=/root/bake XDG_RUNTIME_DIR=/tmp/xdg WAYLAND_DISPLAY=$host PATH=/usr/bin:/bin:/usr/sbin:/sbin "${kenv[@]}" \
    chroot $R dbus-run-session -- kwin_wayland --socket kwin-0 --no-lockscreen >/tmp/kwin-scale.log 2>&1 & kp=$!
  for i in $(seq 100); do [ -S $XDG_RUNTIME_DIR/kwin-0 ] && break; sleep 0.2; done; sleep 2
  st() { WAYLAND_DISPLAY=kwin-0 wayland-info 2>/dev/null | awk '/width: .* px/ && !m {sub(/^[ \t]+/,""); sub(/, refresh.*/,""); m=$0} /logical_width/ && !l {sub(/^[ \t]+/,""); l=$0} END {print m " | " l}'; }
  echo "start (host 2560x1600 @ $S): $(st)"
  swaymsg -q output HEADLESS-1 resolution 1600x2560; sleep 1.5; echo "host rotated 1600x2560: $(st)"
  swaymsg -q output HEADLESS-1 resolution 2560x1600; sleep 1.5; echo "host back 2560x1600: $(st)"
  swaymsg -q '[title=".*"] fullscreen disable, floating enable, resize set 801 533'; sleep 1.5; echo "freeform 801x533 logical: $(st)"
  pgrep -x kwin_wayland >/dev/null && echo "kwin alive" || { echo "KWIN DIED"; tail -3 /tmp/kwin-scale.log; }
  kill $kp $sp 2>/dev/null; pkill -x kwin_wayland; pkill -x dbus-daemon; wait 2>/dev/null; rm -f $XDG_RUNTIME_DIR/wayland-* $XDG_RUNTIME_DIR/sway-ipc.*
done
