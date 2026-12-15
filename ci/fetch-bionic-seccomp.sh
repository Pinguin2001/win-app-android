#!/usr/bin/env bash
# Refresh third_party/bionic-seccomp/<api>/ from AOSP. Usage: ci/fetch-bionic-seccomp.sh [api:branch ...]
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
pairs=("${@:-35:android15-release 36:android16-release main:main}")
for pair in ${pairs[@]}; do
  api="${pair%%:*}"; br="${pair#*:}"; dir="$root/third_party/bionic-seccomp/$api"; mkdir -p "$dir"
  for f in SYSCALLS.TXT SECCOMP_ALLOWLIST_APP.TXT SECCOMP_ALLOWLIST_COMMON.TXT SECCOMP_BLOCKLIST_APP.TXT SECCOMP_BLOCKLIST_COMMON.TXT; do
    curl -fsS "https://android.googlesource.com/platform/bionic/+/refs/heads/$br/libc/$f?format=TEXT" | base64 -d > "$dir/$f"
  done
  echo "updated $api from $br"
done
