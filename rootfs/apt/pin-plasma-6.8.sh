#!/bin/sh
# Pins Plasma 6.8 from the snapshot's experimental suite over testing (ADR-0010). Run after
# `apt-get update` with experimental in the sources; writes the preferences file named by $1
# (default /etc/apt/preferences.d/plasma-6-8.pref; the name must not contain a dot other than
# .pref, or apt ignores it).
# Every experimental binary whose version is 6.8.x or 4:6.8.x gets priority 990; the rest of
# experimental (newer Frameworks, Qt, ...) stays at 1. The list comes from the experimental index:
# apt 3.3 rejects "Pin: version" ("Did not understand pin type version").
set -eu
files=$(apt-get indextargets --format '$(FILENAME)' 'Identifier: Packages' 'Suite: experimental')
pkgs=$(/usr/lib/apt/apt-helper cat-file $files | awk '
  /^Package: /{p=$2} /^Version: /{v=$2; if (v ~ /^(4:)?6\.8\./) print p}' | sort -u | tr '\n' ' ')
[ -n "$pkgs" ] || { echo "no Plasma 6.8 packages in experimental" >&2; exit 1; }
printf 'Package: %s\nPin: release a=experimental\nPin-Priority: 990\n' "$pkgs" \
  > "${1:-/etc/apt/preferences.d/plasma-6-8.pref}"
