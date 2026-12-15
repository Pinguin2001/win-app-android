#!/usr/bin/env bash
# Fail if an APK is larger than the budget (SPEC G6 / §7: APK ≤ 30 MB). Usage: ci/check-apk-size.sh APK [MAX_MB]
set -euo pipefail
apk="${1:?usage: $0 APK [MAX_MB]}"; max_mb="${2:-30}"
size=$(stat -c %s "$apk"); max=$((max_mb * 1000 * 1000))
printf '%s: %.1f MB (budget %d MB)\n' "$apk" "$(echo "$size / 1000000" | bc -l)" "$max_mb"
[ "$size" -le "$max" ] || { echo "APK over budget by $((size - max)) bytes" >&2; exit 1; }
