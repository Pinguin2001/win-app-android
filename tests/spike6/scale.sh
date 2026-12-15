#!/usr/bin/env bash
# SPIKE-6 part 2: set Plasma's scale on KWin's nested output with kscreen-doctor,
# then resize the host window and check the scale survives.
set -u
export XDG_RUNTIME_DIR=/tmp/xdg; mkdir -p -m 0700 $XDG_RUNTIME_DIR
printf 'output HEADLESS-1 resolution 2560x1600 scale 1\ndefault_border none\nfor_window [title=".*"] fullscreen enable\n' > /tmp/sway.cfg
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway -c /tmp/sway.cfg >/dev/null 2>&1 &
for i in $(seq 50); do ls $XDG_RUNTIME_DIR/wayland-? >/dev/null 2>&1 && break; sleep 0.2; done
host=$(basename $(ls $XDG_RUNTIME_DIR/wayland-? | head -1)); export SWAYSOCK=$(ls $XDG_RUNTIME_DIR/sway-ipc.* | head -1)
dbus-run-session -- bash -c "
  WAYLAND_DISPLAY=$host KWIN_COMPOSE=Q kwin_wayland --socket kwin-0 --no-lockscreen >/tmp/kwin.log 2>&1 &
  for i in \$(seq 100); do [ -S $XDG_RUNTIME_DIR/kwin-0 ] && break; sleep 0.2; done; sleep 2
  export WAYLAND_DISPLAY=kwin-0 QT_QPA_PLATFORM=wayland
  logical() { wayland-info 2>/dev/null | grep -E 'logical_width' | sed 's/^ *//' | head -1; }
  echo '== kscreen-doctor -o'; kscreen-doctor -o 2>&1 | sed 's/\x1b\[[0-9;]*m//g' | head -8
  name=\$(kscreen-doctor -j 2>/dev/null | python3 -c 'import json,sys; print(json.load(sys.stdin)[\"outputs\"][0][\"name\"])')
  echo \"output name: \$name\"; echo \"before: \$(logical)\"
  kscreen-doctor output.\$name.scale.1.75 2>&1 | tail -2; sleep 1.5; echo \"after scale 1.75: \$(logical)\"
  SWAYSOCK=$SWAYSOCK swaymsg -q output HEADLESS-1 resolution 1600x2560; sleep 1.5; echo \"after host rotate to 1600x2560: \$(logical)\"
  kscreen-doctor -o 2>&1 | sed 's/\x1b\[[0-9;]*m//g' | grep -iE 'scale|Geometry' | head -3
  kscreen-doctor output.\$name.scale.1 >/dev/null 2>&1; sleep 1; kscreen-doctor output.\$name.scale.1.75 >/dev/null 2>&1; sleep 1.5; echo \"after toggling 1 -> 1.75: \$(logical)\"
  SWAYSOCK=$SWAYSOCK swaymsg -q '[title=\".*\"] fullscreen disable, floating enable, resize set 1400 900'; sleep 1.5; echo \"after freeform 1400x900: \$(logical)\"
  kscreen-doctor output.\$name.scale.1 >/dev/null 2>&1; sleep 1; kscreen-doctor output.\$name.scale.1.75 >/dev/null 2>&1; sleep 1.5; echo \"after toggling 1 -> 1.75: \$(logical)\"
  pgrep -a kwin_wayland >/dev/null && echo 'kwin alive' || { echo 'KWIN DIED'; tail -30 /tmp/kwin.log; }
"
