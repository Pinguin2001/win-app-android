#!/usr/bin/env bash
# Fail if any native file packaged in an APK has a PT_LOAD alignment below 16 KiB (SPEC §4, CLAUDE.md).
# Usage: ci/check-elf-align.sh path/to.apk
set -euo pipefail
apk="${1:?usage: $0 APK}"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
unzip -q -o "$apk" 'lib/*' -d "$tmp" 2>/dev/null || { echo "no native libs in $apk"; exit 0; }
python3 -I "$(dirname "$0")/check-guest-elf-align.py" --root "$tmp/lib" --min 0x4000
