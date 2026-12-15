#!/usr/bin/env bash
# SPIKE-6: does nested kwin_wayland follow the host's xdg_toplevel configure
# sizes (fullscreen, resize, rotation) and the host output's (fractional) scale?
# Host compositor stand-in: headless sway. Runs inside the burrow-spike6 container.
set -u
export XDG_RUNTIME_DIR=/tmp/xdg; mkdir -p -m 0700 $XDG_RUNTIME_DIR
out=/out; mkdir -p $out
cat > /tmp/sway.cfg <<'CFG'
output HEADLESS-1 resolution 1920x1080 scale 1
default_border none
for_window [title=".*"] fullscreen enable
CFG
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway -c /tmp/sway.cfg > $out/sway.log 2>&1 &
for i in $(seq 50); do ls $XDG_RUNTIME_DIR/wayland-* >/dev/null 2>&1 && break; sleep 0.2; done
host=$(basename $(ls $XDG_RUNTIME_DIR/wayland-? | head -1)); export SWAYSOCK=$(ls $XDG_RUNTIME_DIR/sway-ipc.* | head -1)
echo "host compositor socket: $host"

# Nested KWin, software compositing (Tier S).
WAYLAND_DISPLAY=$host KWIN_COMPOSE=Q QT_QPA_PLATFORM=wayland dbus-run-session -- \
  kwin_wayland --socket kwin-0 --no-lockscreen --xwayland > $out/kwin.log 2>&1 &
for i in $(seq 100); do [ -S $XDG_RUNTIME_DIR/kwin-0 ] && break; sleep 0.2; done
sleep 2
WAYLAND_DISPLAY=kwin-0 foot > /dev/null 2>&1 &
sleep 2

kwin_output() { # print KWin's output as its clients see it
  WAYLAND_DISPLAY=kwin-0 wayland-info 2>/dev/null | awk '
    /interface: .wl_output/ {o=1}
    o && /width:.*px, height:/ {print "  mode " $0}
    o && /scale:/ {print "  " $0}
    /xdg_output_v1/ {x=1}
    x && /logical_width|logical_height|logical_x/ {print "  " $0}
    /fractional_scale/ {print "  global: " $0}' | sed 's/  */ /g' | sort -u
}
step() { echo "== $1"; sleep 1.5; kwin_output; WAYLAND_DISPLAY=$host grim $out/$2.png 2>/dev/null && echo "  screenshot $2.png"; }

step "initial (host output 1920x1080, scale 1, KWin window fullscreen)" 01-initial
swaymsg -q output HEADLESS-1 resolution 1080x1920; step "host output rotated to 1080x1920" 02-rotated
swaymsg -q output HEADLESS-1 resolution 2560x1600; step "host output resized to 2560x1600 (tablet)" 03-tablet
swaymsg -q '[title=".*"] fullscreen disable'; swaymsg -q '[title=".*"] floating enable, resize set 1200 800'; step "freeform window 1200x800 (DeX-style)" 04-freeform
swaymsg -q '[title=".*"] resize set 900 1000'; step "freeform window resized to 900x1000" 05-freeform-resize
swaymsg -q '[title=".*"] fullscreen enable'; swaymsg -q output HEADLESS-1 scale 1.5; step "fullscreen, host output scale 1.5 (fractional)" 06-scale-1.5
swaymsg -q output HEADLESS-1 scale 2; step "host output scale 2" 07-scale-2
echo "== kwin log (wayland backend / compositing lines)"; grep -iE "backend|composit|qpainter|egl|drm|scale" $out/kwin.log | head -20
