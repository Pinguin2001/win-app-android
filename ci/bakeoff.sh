#!/usr/bin/env bash
# Base-image bake-off (O3): Debian testing vs Alpine stable vs Arch, same desktop set.
# Builds one image per distro, then a runner image holding all three rootfs + proot,
# and runs: size, fractional-scale test, Plasma session start (native and under proot),
# and a path-syscall count. Results: build/bakeoff/results/. x86_64 only (see README).
# Usage: ci/bakeoff.sh [build|run|apps|all]   (default all = build, run, apps). Needs docker.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
t="$root/tests/bakeoff"; out="$root/build/bakeoff"; mkdir -p "$out/results"
ALPINE_VER=3.25.1
step=${1:-all}
for tool in docker curl zstd python3; do command -v $tool >/dev/null || { echo "missing: $tool"; exit 1; }; done

fetch_bases() {
  cd "$out"
  if ! docker image inspect burrow-bake-base-alpine >/dev/null 2>&1; then
    f=alpine-minirootfs-$ALPINE_VER-x86_64.tar.gz
    curl -sSfLO "https://dl-cdn.alpinelinux.org/alpine/v${ALPINE_VER%.*}/releases/x86_64/$f"
    curl -sSfL "https://dl-cdn.alpinelinux.org/alpine/v${ALPINE_VER%.*}/releases/x86_64/$f.sha256" | sha256sum -c -
    docker import "$f" burrow-bake-base-alpine
  fi
  if ! docker image inspect burrow-bake-base-arch >/dev/null 2>&1; then
    f=archlinux-bootstrap-x86_64.tar.zst
    curl -sSfLO "https://geo.mirror.pkgbuild.com/iso/latest/$f"
    curl -sSfL https://geo.mirror.pkgbuild.com/iso/latest/sha256sums.txt | grep " $f\$" | sha256sum -c -
    # Strip the root.x86_64/ prefix inside a container (keeps symlinks and modes intact).
    docker run --rm -v "$out:/w" debian:trixie sh -c \
      'apt-get update -qq >/dev/null && apt-get install -y -qq zstd >/dev/null && mkdir /r &&
       tar --zstd -xpf /w/archlinux-bootstrap-x86_64.tar.zst -C /r --strip-components=1 && tar -C /r -cf - .' \
      | docker import - burrow-bake-base-arch
  fi
}

build() {
  fetch_bases
  # Build context: the package list plus an optional CA for a TLS-intercepting proxy
  # (BAKEOFF_EXTRA_CA, e.g. a sandbox egress proxy). The CA is used during the build only.
  bctx="$out/build-ctx"; rm -rf "$bctx"; mkdir -p "$bctx"; cp "$t/packages.txt" "$bctx/"
  if [ -n "${BAKEOFF_EXTRA_CA:-}" ]; then cp "$BAKEOFF_EXTRA_CA" "$bctx/extra-ca.crt"; else : > "$bctx/extra-ca.crt"; fi
  for d in debian alpine arch; do
    docker build -q -t burrow-bake-$d -f "$t/Dockerfile.$d" "$bctx" >/dev/null
    echo "built burrow-bake-$d"
  done
  proot="$("$root/ci/build-proot-host.sh" "$root/build/exec-sim/proot")"
  ctx="$out/runner-ctx"; rm -rf "$ctx"; mkdir -p "$ctx"
  cp "$proot" "$ctx/proot"; cp "$t"/{session.sh,measure.py,scale.sh} "$ctx/"
  docker build -q -t burrow-bake-runner -f "$t/Dockerfile.runner" "$ctx" >/dev/null
  echo "built burrow-bake-runner"
}

sizes() {
  { printf "distro\tkwin\tinstalled_MiB\tzstd19_MiB\n"
    for d in debian alpine arch; do
      c=$(docker create burrow-bake-$d true)
      raw=$(docker export "$c" | wc -c)
      z=$(docker export "$c" | zstd -19 -T0 -q -c | wc -c)
      docker rm "$c" >/dev/null
      printf "%s\t%s\t%d\t%d\n" "$d" "$(kwin_version $d)" $((raw/1048576)) $((z/1048576))
    done; } | tee "$out/results/sizes.tsv"
}

kwin_version() {
  case $1 in
    debian) docker run --rm burrow-bake-$1 dpkg-query -W -f '${Version}' kwin-wayland ;;
    alpine) docker run --rm burrow-bake-$1 sh -c "apk info -e -v kwin | sed 's/^kwin-//'" ;;
    arch)   docker run --rm burrow-bake-$1 sh -c "pacman -Q kwin | cut -d' ' -f2" ;;
  esac
}

runner() { docker run --rm --shm-size 1g --cap-add SYS_ADMIN --cap-add SYS_NICE --cap-add SYS_PTRACE \
  --security-opt seccomp=unconfined --security-opt apparmor=unconfined -v "$out/results:/results" burrow-bake-runner "$@"; }

run() {
  sizes
  for d in debian alpine arch; do
    runner /opt/bake/scale.sh "$d" > "$out/results/scale-$d.txt" 2>&1 || true
    for mode in native proot; do
      runner /opt/bake/session.sh "$d" "$mode" 3 > "$out/results/session-$d-$mode.txt" 2>&1 || true
    done
    runner /opt/bake/session.sh "$d" strace 1 > "$out/results/syscalls-$d.txt" 2>&1 || true
  done
  python3 "$t/summarize.py" "$out/results" | tee "$out/results/summary.md"
}

# Workload without KWin (see session.sh): runs on every base.
run_apps() {
  for d in debian alpine arch; do
    for mode in native proot; do
      runner env WORKLOAD=apps /opt/bake/session.sh "$d" "$mode" 3 > "$out/results/apps-$d-$mode.txt" 2>&1 || true
    done
    runner env WORKLOAD=apps /opt/bake/session.sh "$d" strace 1 > "$out/results/apps-syscalls-$d.txt" 2>&1 || true
  done
  python3 "$t/summarize.py" "$out/results" | tee "$out/results/summary.md"
}

case $step in build) build ;; run) run ;; apps) run_apps ;; all) build; run; run_apps ;; *) echo "usage: $0 [build|run|apps|all]"; exit 2 ;; esac
