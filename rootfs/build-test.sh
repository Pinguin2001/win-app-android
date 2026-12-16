#!/usr/bin/env bash
# Tiny arm64 test rootfs for the instrumented test and the M1 "hello" (SPEC §10.3):
# glibc, bash, dash, busybox applets, and Burrow's guest test binaries in /opt/burrow-tests
# (sigsys-probe, exec-probe, burrow-bench); for the host compositor (M2) foot,
# weston-simple-shm, burrow-subsurfaces, a cursor theme and the Compose tables. weston-simple-shm is taken alone
# from the weston package (it only needs libwayland-client): weston's full closure (Mesa,
# LLVM, …) would make this image ~150 MB.
#
# Built with mmdebstrap's "extract" variant from a pinned snapshot of Debian testing
# (ADR-0003): packages are only unpacked, no maintainer script runs, so no qemu is needed.
#
# Usage: rootfs/build-test.sh [--arch arm64|amd64] [--snapshot YYYYMMDDTHHMMSSZ] [--out DIR]
#        (amd64 is for the desktop simulation, ci/proot-hello-sim.sh)
# Needs: mmdebstrap, zstd, aarch64-linux-gnu-gcc, cargo (+ aarch64-unknown-linux-gnu target),
#        python3, and a current Debian archive keyring (rootfs/keyring.sh).
# Output: DIR/test-rootfs-<arch>.tar.zst (+ .sha256), default DIR=out.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
snapshot="$(cat "$root/rootfs/SNAPSHOT")"
out="$root/out"
arch=arm64
while [ $# -gt 0 ]; do
  case "$1" in
    --arch) arch="$2"; shift 2 ;;
    --snapshot) snapshot="$2"; shift 2 ;;
    --out) out="$2"; shift 2 ;;
    *) echo "usage: $0 [--arch arm64|amd64] [--snapshot TIMESTAMP] [--out DIR]" >&2; exit 2 ;;
  esac
done
mkdir -p "$out" "$root/build"
work="$(mktemp -d -p "$root/build" rootfs-work.XXXXXX)"; trap 'rm -rf "$work"' EXIT
mirror="https://snapshot.debian.org/archive/debian/$snapshot"
# Reproducible: every timestamp comes from the snapshot.
export SOURCE_DATE_EPOCH="$(date -u -d "$(echo "$snapshot" | sed -E 's/(....)(..)(..)T(..)(..)(..)Z/\1-\2-\3 \4:\5:\6/')" +%s)"

# Guest test binaries (glibc, built for the target architecture).
case "$arch" in
  arm64) cc=aarch64-linux-gnu-gcc; rust_target=aarch64-unknown-linux-gnu; policy_arch=arm64 ;;
  amd64) cc=cc; rust_target=x86_64-unknown-linux-gnu; policy_arch=x86_64 ;;
  *) echo "unsupported arch $arch" >&2; exit 2 ;;
esac
gen="$work/gen"; mkdir -p "$gen"
python3 "$root/ci/gen-sigsys-policy.py" emit-c --arch "$policy_arch" --api all > "$gen/blocked.h"
$cc -O2 -Wall -I"$gen" -o "$gen/sigsys-probe" "$root/tests/sigsys/sigsys-probe.c"
$cc -O2 -Wall -o "$gen/exec-probe" "$root/tests/exec/exec-probe.c" -ldl
(cd "$root/rust" && cargo build -q --release -p burrow-bench -p burrow-testclients --target "$rust_target")
cp "$root/rust/target/$rust_target/release/burrow-bench" "$root/rust/target/$rust_target/release/burrow-subsurfaces" "$gen/"

rfs="$work/rootfs"
"$root/rootfs/mmdebstrap.sh" --quiet --variant=extract --architectures="$arch" \
  --include=base-files,libc6,libgcc-s1,bash,dash,busybox,foot,fonts-dejavu-core,libwayland-client0,dmz-cursor-theme \
  --keyring="$("$root/rootfs/keyring.sh")" \
  --aptopt='Acquire::Check-Valid-Until "false"' --skip=cleanup/apt/lists \
  testing "$rfs" "$mirror"
"$root/rootfs/mmdebstrap.sh" --chown-to-caller "$rfs"

# Single files from packages whose dependencies we do not want, from the .debs named in the
# apt lists mmdebstrap verified (signed Release → Packages → SHA-256 of the .deb):
# weston-simple-shm (needs only libwayland-client) and the C.UTF-8 locale from libc-bin
# (LANG=C.UTF-8 in every guest command; foot refuses to start without a UTF-8 locale).
deb_field() { awk -v RS= -v p="$2" -v f="$3" '$0 ~ "(^|\n)Package: " p "\n" { n = split($0, l, "\n"); for (i = 1; i <= n; i++) if (l[i] ~ "^" f ": ") { sub("^" f ": ", "", l[i]); print l[i] } }' "$1"; }
extract_from_deb() { # package path-in-package...
  local pkgs file sha pkg="$1"; shift
  pkgs="$(ls "$rfs"/var/lib/apt/lists/*_main_binary-"$arch"_Packages)"
  file="$(deb_field "$pkgs" "$pkg" Filename)"; sha="$(deb_field "$pkgs" "$pkg" SHA256)"
  curl -sSfL -o "$work/$pkg.deb" "$mirror/$file"
  echo "$sha  $work/$pkg.deb" | sha256sum -c --quiet
  dpkg-deb --fsys-tarfile "$work/$pkg.deb" | tar -x -C "$rfs" "$@"
}
extract_from_deb weston ./usr/bin/weston-simple-shm
extract_from_deb libc-bin ./usr/lib/locale/C.utf8
# XKB Compose tables for dead keys (foot maps C.UTF-8 to en_US.UTF-8 through these files).
extract_from_deb libx11-data ./usr/share/X11/locale/compose.dir ./usr/share/X11/locale/locale.alias \
  ./usr/share/X11/locale/locale.dir ./usr/share/X11/locale/en_US.UTF-8
# The cursor theme clients load as "default" (update-alternatives did not run): exercises the
# client cursor surface → PointerIcon path on device.
rm -rf "$rfs/usr/share/icons/DMZ-Black"
mkdir -p "$rfs/usr/share/icons/default"
printf '[Icon Theme]\nInherits=DMZ-White\n' > "$rfs/usr/share/icons/default/index.theme"

# busybox applets the probes and the M1 hello use (no maintainer script ran to install them).
# /usr/bin/env is required: proot runs every guest command through `env -i`.
for applet in cat chmod cp date echo env false grep head id kill ln ls mkdir mv ps pwd \
              readlink rm sed sleep sort stat tail touch tr true uname wc which xargs; do
  [ -e "$rfs/usr/bin/$applet" ] || ln -s busybox "$rfs/usr/bin/$applet"
done
[ -e "$rfs/usr/bin/sh" ] || ln -s dash "$rfs/usr/bin/sh"
mkdir -p "$rfs/opt/burrow-tests" "$rfs/root" "$rfs/home/user" "$rfs/tmp" "$rfs/run"
install -m 0555 "$gen/sigsys-probe" "$gen/exec-probe" "$gen/burrow-bench" "$rfs/opt/burrow-tests/"
# Host compositor test client (subsurfaces as overlay layers, M2); on PATH like foot.
install -m 0555 "$gen/burrow-subsurfaces" "$rfs/usr/bin/"
printf 'root:x:0:0:root:/root:/bin/bash\nuser:x:1000:1000:Burrow user:/home/user:/bin/bash\n' > "$rfs/etc/passwd"
printf 'root:x:0:\nuser:x:1000:\n' > "$rfs/etc/group"
echo "burrow-test" > "$rfs/etc/hostname"
# Drop what a test rootfs never needs.
rm -rf "$rfs/usr/share/doc" "$rfs/usr/share/man" "$rfs/usr/share/info" "$rfs/usr/share/locale" \
       "$rfs/var/cache/apt" "$rfs/var/lib/apt/lists" "$rfs/usr/lib/$(ls "$rfs/usr/lib" | grep -- '-linux-gnu$')/gconv"
# Terminfo: foot's own entries and the basics only (the full database is 7.7 MB).
for d in "$rfs/usr/share/terminfo" "$rfs/usr/lib/terminfo" "$rfs/etc/terminfo"; do
  [ -d "$d" ] || continue
  find "$d" \( -type f -o -type l \) \
    | { grep -Ev '/(foot|foot\+base|foot-direct|xterm|xterm-256color|dumb|linux|vt100)$' || true; } | xargs -r rm -f
done

name="test-rootfs-$arch.tar.zst"
tar --sort=name --numeric-owner --owner=0 --group=0 --mtime="@$SOURCE_DATE_EPOCH" \
    --pax-option=exthdr.name=%d/PaxHeaders/%f,delete=atime,delete=ctime \
    -C "$rfs" -cf - . | zstd -q -19 --long=27 -T0 -o "$out/$name" -f
(cd "$out" && sha256sum "$name" > "$name.sha256")
echo "$out/$name: $(du -h "$out/$name" | cut -f1) compressed, $(du -sh "$rfs" | cut -f1) unpacked (snapshot $snapshot)"
