#!/usr/bin/env bash
# SPIKE-6 part 3: host advertises fractional scale S (sway output scale S) AND the
# agent sets KWin's nested output to the same S. Then rotate / freeform-resize.
set -u
S=${S:-1.75}
export XDG_RUNTIME_DIR=/tmp/xdg; mkdir -p -m 0700 $XDG_RUNTIME_DIR
printf "output HEADLESS-1 resolution 2560x1600 scale $S\ndefault_border none\nfor_window [title=\".*\"] fullscreen enable\n" > /tmp/sway.cfg
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway -c /tmp/sway.cfg >/dev/null 2>&1 &
for i in $(seq 50); do ls $XDG_RUNTIME_DIR/wayland-? >/dev/null 2>&1 && break; sleep 0.2; done
host=$(basename $(ls $XDG_RUNTIME_DIR/wayland-? | head -1)); export SWAYSOCK=$(ls $XDG_RUNTIME_DIR/sway-ipc.* | head -1)
dbus-run-session -- bash -c "
  WAYLAND_DISPLAY=$host KWIN_COMPOSE=Q kwin_wayland --socket kwin-0 --no-lockscreen >/tmp/kwin.log 2>&1 &
  for i in \$(seq 100); do [ -S $XDG_RUNTIME_DIR/kwin-0 ] && break; sleep 0.2; done; sleep 2
  export WAYLAND_DISPLAY=kwin-0 QT_QPA_PLATFORM=wayland LANG=C.UTF-8
  st() { m=\$(wayland-info 2>/dev/null | grep -E 'width: .* px' | head -1 | sed 's/^ *//;s/, refresh.*//'); l=\$(wayland-info 2>/dev/null | grep logical_width | head -1 | sed 's/^ *//'); echo \"\$m | \$l\"; }
  echo \"start (host 2560x1600 @ $S): \$(st)\"
  kscreen-doctor output.WL-0.scale.$S >/dev/null 2>&1; sleep 1.5; echo \"KWin output scale set to $S: \$(st)\"
  SWAYSOCK=$SWAYSOCK swaymsg -q output HEADLESS-1 resolution 1600x2560; sleep 1.5; echo \"host rotated 1600x2560: \$(st)\"
  SWAYSOCK=$SWAYSOCK swaymsg -q output HEADLESS-1 resolution 2560x1600; sleep 1.5; echo \"host back 2560x1600: \$(st)\"
  SWAYSOCK=$SWAYSOCK swaymsg -q '[title=\".*\"] fullscreen disable, floating enable, resize set 801 533'; sleep 1.5; echo \"freeform 801x533 logical (odd sizes): \$(st)\"
  SWAYSOCK=$SWAYSOCK swaymsg -q '[title=\".*\"] resize set 1001 677'; sleep 1.5; echo \"freeform 1001x677 logical: \$(st)\"
  pgrep kwin_wayland >/dev/null && echo 'kwin alive' || { echo 'KWIN DIED'; grep -iE 'error|broke' /tmp/kwin.log | tail -3; }
  kscreen-doctor -o 2>/dev/null | sed 's/\x1b\[[0-9;]*m//g' | grep -E 'Scale|Geometry'
"
