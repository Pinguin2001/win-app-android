#!/usr/bin/env bash
# SPIKE-1 simulation (runs inside a Debian container with CAP_SYS_ADMIN).
# The guest rootfs lives on a noexec tmpfs, so mmap(PROT_EXEC) of its files fails
# with EPERM, as Android's SELinux would deny executable mappings of app data.
#   Strategy A (direct mapping) must fail here; Strategy B (memfd) must work.
# Usage: exec-sim.sh /path/to/proot
set -u
PROOT=$1
apt-get update -qq >/dev/null && apt-get install -y -qq libtalloc2 python3 >/dev/null 2>&1
mkdir -p /rfs && mount -t tmpfs -o ${MOUNTOPTS:-noexec},size=2g tmpfs /rfs
cp -a --one-file-system /bin /etc /lib /lib64 /sbin /usr /var /root /rfs/ 2>/dev/null; mkdir -p /rfs/{proc,sys,dev,tmp,home}
echo "rootfs on: $(findmnt -no OPTIONS /rfs)"
export PROOT_TMP_DIR=/tmp/proot-tmp; mkdir -p $PROOT_TMP_DIR
run() { # name, env, command...
  local name=$1 env=$2; shift 2
  local out rc t0 t1
  t0=$(date +%s%N)
  out=$(env $env $PROOT -r /rfs -b /proc -b /dev -b /sys "$@" 2>&1); rc=$?
  t1=$(date +%s%N)
  printf "%-46s rc=%-3s %6d ms  %s\n" "$name" "$rc" $(( (t1 - t0) / 1000000 )) "$(echo "$out" | tail -1 | cut -c1-70)"
}
for strat in A B; do
  env=""; [ $strat = B ] && env="PROOT_BURROW_EXEC_MEMFD=1"
  echo "== Strategy $strat"
  run "/bin/true" "$env" /bin/true
  run "bash -c echo" "$env" /bin/bash -c 'echo hello from bash'
  run "python3 (dlopen of extension modules)" "$env" /usr/bin/python3 -c 'import ctypes, json, ssl, hashlib; print("python ok", ctypes.CDLL("libm.so.6").cos)'
  run "sh pipeline of 50 execs" "$env" /bin/sh -c 'for i in $(seq 50); do /bin/true; done; echo pipeline ok'
  run "ldd /bin/ls" "$env" /usr/bin/ldd /bin/ls
done
echo "== memfd sharing: two processes map the same libc copy?"
PROOT_BURROW_EXEC_MEMFD=1 $PROOT -r /rfs -b /proc /bin/sh -c 'grep -m1 "libc.so" /proc/self/maps; /bin/sh -c "grep -m1 libc.so /proc/self/maps"'
