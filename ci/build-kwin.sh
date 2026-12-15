#!/usr/bin/env bash
# Build KWin with Burrow's patches (patches/kwin, see ADR-0005) and test it nested on a
# headless host compositor that offers no linux-dmabuf, the way the app's compositor does.
# Usage: ci/build-kwin.sh [build|test|all]   (default all). Needs docker and the bake-off
# images (ci/bakeoff.sh build). x86_64 desktop only; the arm64 build lands with M5.
#   test: Plasma start, native and under proot, with KWin on llvmpipe and on Zink (lavapipe).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
KWIN_VER=6.8.4
KWIN_SHA256=f5aab060c861f0961b747585da631d7bd781052d5096335af2afbec535daad2b
out="$root/build/kwin"; src="$out/kwin-$KWIN_VER"; mkdir -p "$out" "$root/build/bakeoff/results"
step=${1:-all}

build() {
  cd "$out"
  f=kwin-$KWIN_VER.tar.xz
  [ -f "$f" ] || curl -sSfLO "https://download.kde.org/stable/plasma/$KWIN_VER/$f"
  echo "$KWIN_SHA256  $f" | sha256sum -c - >/dev/null
  rm -rf "$src"; tar -xf "$f"
  for p in "$root"/patches/kwin/*.patch; do patch -s -d "$src" -p1 < "$p"; echo "applied $(basename "$p")"; done
  ctx="$out/ctx"; rm -rf "$ctx"; mkdir -p "$ctx"
  if [ -n "${BAKEOFF_EXTRA_CA:-}" ]; then cp "$BAKEOFF_EXTRA_CA" "$ctx/extra-ca.crt"; else : > "$ctx/extra-ca.crt"; fi
  docker build -q -t burrow-kwin-dev -f "$root/tests/kwin/Dockerfile.kwdev" "$ctx" >/dev/null
  mkdir -p "$out/build"; rm -rf "$out/stage"
  docker run --rm -v "$src:/src:ro" -v "$out:/out" burrow-kwin-dev sh -ec '
    cmake -G Ninja -B /out/build -S /src -DCMAKE_BUILD_TYPE=RelWithDebInfo -DCMAKE_CXX_FLAGS=-g0 \
      -DCMAKE_INSTALL_PREFIX=/usr -DKDE_INSTALL_LIBEXECDIR=lib -DBUILD_TESTING=OFF >/out/configure.log
    ninja -C /out/build > /out/build.log
    DESTDIR=/out/stage cmake --install /out/build > /out/install.log'
  echo "staged into $out/stage"
}

test_gl() {
  ctx="$out/test-ctx"; rm -rf "$ctx"; mkdir -p "$ctx"
  cp -a "$out/stage" "$ctx/stage"; cp "$root"/tests/bakeoff/{session.sh,measure.py,scale.sh,steady.sh} "$ctx/"
  docker build -q -t burrow-kwin-test -f "$root/tests/kwin/Dockerfile.kwtest" "$ctx" >/dev/null
  run() { docker run --rm --shm-size 1g --cap-add SYS_ADMIN --cap-add SYS_NICE --cap-add SYS_PTRACE \
      --security-opt seccomp=unconfined --security-opt apparmor=unconfined \
      -v "$root/build/bakeoff/results:/results" burrow-kwin-test "$@"; }
  for gl in llvmpipe zink; do
    run env KWIN_GL=$gl /opt/bake/scale.sh arch | tee "$root/build/bakeoff/results/scale-arch-gl-$gl.txt"
    for mode in native proot; do
      run env KWIN_GL=$gl /opt/bake/session.sh arch $mode 3 | tee "$root/build/bakeoff/results/session-arch-$mode-gl-$gl.txt"
    done
  done
}

case $step in
  build) build ;;
  test) test_gl ;;
  all) build; test_gl ;;
  *) echo "usage: $0 [build|test|all]"; exit 2 ;;
esac
