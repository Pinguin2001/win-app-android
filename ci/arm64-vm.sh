#!/usr/bin/env bash
# sigsys-probe on real arm64 kernels without a device: a QEMU (TCG) arm64 VM whose initramfs is
# the arm64 test rootfs plus a static glibc build of proot (+ patches/proot) and the probes.
# As on a device, proot starts with the signal mask of an Android app process
# (tests/sigsys/art-sigmask.c) and the first guest process installs Android's seccomp filter
# (tests/sigsys/sigsys-sim.c, arm64 table); tests/sigsys/guest-filter.c checks that a guest's
# own filter keeps its SIGSYS. Kernels (Debian, pinned by hash):
#   7.3     7.3.8 cloud-arm64 (the image's snapshot)
#   5.15    5.15.15 cloud-arm64 (bullseye-backports), the Tab S9's kernel series
# (Debian's arm64-16k kernel does not reach the console under QEMU TCG here; not offered yet.)
# Usage: ci/arm64-vm.sh [KERNEL...]   (default: both)
# Needs: qemu-system-aarch64, aarch64-linux-gnu-gcc (+ static libc), cpio, gawk, zstd, docker
#        (only to build the test rootfs if missing), dpkg-deb.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
b="$root/build/arm64-vm"
mkdir -p "$b/kernels"
cc=aarch64-linux-gnu-gcc
snap=https://snapshot.debian.org

kernel() { # name -> path of vmlinuz
  local url sha
  case "$1" in
    7.3) url="$snap/archive/debian/20261215T000000Z/pool/main/l/linux-signed-arm64/linux-binary-7.3.8+deb14-cloud-arm64_7.3.8-1_arm64.deb"
         sha=192729bbae30ca2d770c715b49af214567ea06df4b1f314196531f7531238acb ;;
    5.15) url="$snap/file/adbc5d69d7ec985e666f71612ca2eaa62c676256"  # linux-image-5.15.0-0.bpo.3-cloud-arm64_5.15.15-2~bpo11+1
         sha=506eccb1e31aafb774f924459afbfe194e0522d87d5e110f15f3a91499140e49 ;;
    *) echo "unknown kernel $1" >&2; exit 2 ;;
  esac
  local d="$b/kernels/$1"
  if [ ! -d "$d/x" ]; then
    curl -fsSL -o "$d.deb" "$url"
    echo "$sha  $d.deb" | sha256sum -c --quiet
    mkdir -p "$d/x" && dpkg-deb -x "$d.deb" "$d/x"
  fi
  find "$d/x" -name 'vmlinuz*' | head -1
}

# proot for arm64 glibc, static (talloc as in native/build-proot-android.sh; no 32-bit loader).
# Rebuilt when the submodule commit or a patch changes.
pstamp="$( (git -C "$root/third_party/proot" rev-parse HEAD; cat "$root"/patches/proot/*.patch) | sha256sum | cut -c1-16)"
if [ ! -x "$b/proot/src/proot" ] || [ "$(cat "$b/proot.stamp" 2>/dev/null)" != "$pstamp" ]; then
  rm -rf "$b/talloc" "$b/proot"; mkdir -p "$b/talloc" "$b/proot"
  curl -fsSL -o "$b/talloc.tgz" https://deb.debian.org/debian/pool/main/t/talloc/talloc_2.4.2.orig.tar.gz
  echo "85ecf9e465e20f98f9950a52e9a411e14320bc555fa257d87697b7e7a9b1d8a6  $b/talloc.tgz" | sha256sum -c --quiet
  tar -xzf "$b/talloc.tgz" -C "$b/talloc" --strip-components=1
  $cc -O2 -c -include limits.h -DTALLOC_BUILD_VERSION_MAJOR=2 -DTALLOC_BUILD_VERSION_MINOR=4 \
    -DTALLOC_BUILD_VERSION_RELEASE=2 -I"$root/native/talloc-shim" -I"$b/talloc" "$b/talloc/talloc.c" -o "$b/talloc/talloc.o"
  aarch64-linux-gnu-ar rcs "$b/talloc/libtalloc.a" "$b/talloc/talloc.o"
  git -C "$root/third_party/proot" archive --format=tar HEAD | tar -x -C "$b/proot"
  for p in "$root"/patches/proot/*.patch; do patch -s -d "$b/proot" -p1 < "$p"; done
  sed -i 's/^\(\s*\)#define HAS_LOADER_32BIT true/\1\/* no 32-bit loader in the VM build *\//' "$b/proot/src/arch.h"
  make -s -C "$b/proot/src" -j"$(nproc)" proot loader/loader AWK=gawk CC=$cc \
    STRIP=aarch64-linux-gnu-strip OBJCOPY=aarch64-linux-gnu-objcopy PROOT_UNBUNDLE_LOADER=/nonexistent \
    CFLAGS='-O2 -Wno-error=implicit-function-declaration -DPROOT_UNBUNDLE_LOADER=\"/nonexistent\"' \
    CPPFLAGS="-D_FILE_OFFSET_BITS=64 -D_GNU_SOURCE -I. -I$b/talloc" LDFLAGS="-static -L$b/talloc -ltalloc" 2>/dev/null
  echo "$pstamp" > "$b/proot.stamp"
fi

# Initramfs: the arm64 test rootfs (installed by burrow-runtime, as the app does) + /vm tools.
python3 "$root/ci/gen-sigsys-policy.py" emit-c --arch arm64 --api 35 > "$b/blocked.h"
[ -s "$root/build/test-rootfs/test-rootfs-arm64.tar.zst" ] || "$root/rootfs/build-test.sh" --arch arm64 --out "$root/build/test-rootfs"
rm -rf "$b/img"
(cd "$root/rust" && cargo run -q --release --example burrow-rt -p burrow-runtime -- \
  install "$root/build/test-rootfs/test-rootfs-arm64.tar.zst" "$b/img" vm >/dev/null)
r="$b/img/vm/rootfs"; mkdir -p "$r/vm"
for t in sigsys-sim sigsys-probe art-sigmask guest-filter; do $cc -static -O2 -pthread -I"$b" -o "$r/vm/$t" "$root/tests/sigsys/$t.c"; done
cp "$b/proot/src/proot" "$b/proot/src/loader/loader" "$r/vm/"
cat > "$r/init" <<'EOF'
#!/bin/sh
busybox mount -t proc proc /proc; busybox mount -t sysfs sys /sys
busybox mount -t devtmpfs dev /dev; busybox mount -t tmpfs tmp /tmp
export PROOT_LOADER=/vm/loader PROOT_TMP_DIR=/tmp PROOT_BURROW_RESET_SIGNALS=1 PATH=/usr/bin:/bin
echo "=== kernel $(uname -r)"
for opts in "" "-0 --sysvipc"; do
  /vm/art-sigmask /vm/proot $opts -r / /vm/sigsys-sim /vm/sigsys-probe > /tmp/p.log 2>&1
  echo "=== proot ${opts:-(plain)}: exit $? $(grep -E '^summary' /tmp/p.log)"
  grep -E "signal state|check|KILLED|WRONG|INHERITED" /tmp/p.log | sed 's/^/    /'
done
# A guest's own seccomp filter (Firefox's sandbox): its SIGSYS reach its handler.
/vm/art-sigmask /vm/proot -r / /vm/sigsys-sim /vm/guest-filter > /tmp/g.log 2>&1
echo "=== proot guest filter: exit $? $(grep -E '^guest-filter' /tmp/g.log)"
echo "=== end"; echo o > /proc/sysrq-trigger; sleep 10
EOF
chmod 755 "$r/init"
(cd "$r" && find . | cpio -o -H newc --quiet | gzip -1) > "$b/initrd.gz"

fail=0
for k in "${@:-7.3 5.15}"; do
  for k1 in $k; do
    log="$b/vm-$k1.log"
    timeout 1800 qemu-system-aarch64 -M virt -cpu max -accel tcg,thread=multi -smp 4 -m 1024 \
      -nographic -no-reboot -kernel "$(kernel "$k1")" -initrd "$b/initrd.gz" \
      -append "console=ttyAMA0 rdinit=/init quiet panic=-1" > "$log" 2>&1 || true
    grep -a '^ *=== \|^    ' "$log" | grep -v '=== end' || true
    grep -aq "=== end" "$log" && ! grep -aE "=== proot.*exit [^0]" "$log" >/dev/null || { echo "arm64-vm $k1: FAIL"; fail=1; }
  done
done
[ "$fail" -eq 0 ] && echo "arm64-vm: PASS" || { echo "arm64-vm: FAIL"; exit 1; }
