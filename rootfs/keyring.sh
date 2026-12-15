#!/usr/bin/env bash
# Prints the path of a Debian archive keyring that can verify testing (ADR-0003).
# The host's debian-archive-keyring is used when it has the current archive keys (a Debian
# testing host or CI container). Otherwise the keyring is copied from the official
# debian:testing container image, the same trust root as the build containers.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
host=/usr/share/keyrings/debian-archive-keyring.gpg
cached="$root/build/debian-archive-keyring.gpg"
# Release keys of the archive that signs trixie and later (Debian 13 automatic signing keys).
need="6ED0E7B82643E131 78DBA3BC47EF2265"
has_keys() {
  local listing; listing="$(gpg --no-default-keyring --keyring "$1" --with-colons --list-keys 2>/dev/null)" || return 1
  local id; for id in $need; do grep -qi "$id" <<<"$listing" || return 1; done
}
for ring in "$host" "$cached"; do
  if [ -s "$ring" ] && has_keys "$ring"; then echo "$ring"; exit 0; fi
done
mkdir -p "$(dirname "$cached")"
docker run --rm debian:testing cat /usr/share/keyrings/debian-archive-keyring.gpg > "$cached.tmp"
mv "$cached.tmp" "$cached"
has_keys "$cached" || { echo "keyring.sh: debian:testing keyring lacks $need" >&2; exit 1; }
echo "$cached"
