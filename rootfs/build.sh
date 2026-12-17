#!/usr/bin/env bash
# Burrow guest image (SPEC §6.5): Debian testing from a pinned snapshot (ADR-0003).
#
# M1 builds the base profile (no desktop); M3 adds --profile full (rootfs/packages.txt).
# Packages are installed and configured under qemu-user (binfmt) for arm64.
#
# Usage: rootfs/build.sh [--arch arm64|amd64] [--profile base|full] [--snapshot TS]
#                        [--version V] [--out DIR] [--sign SECRET_KEY_FILE] [--deb FILE.deb]...
#   --deb: extra local packages installed last, in one dpkg run (burrow-guest from
#          rootfs/debian/build-guest-deb.sh, Burrow's KWin from rootfs/debian/build-kwin-deb.sh,
#          Burrow's Mesa from rootfs/debian/build-mesa-deb.sh);
#          must lie inside the repository (the builder container mounts it).
# The full profile takes Plasma 6.8 from the snapshot's experimental suite, pinned by
# rootfs/apt/pin-plasma-6.8.sh; the pin stays in the image (ADR-0010).
# Output (DIR, default out/rootfs):
#   rootfs-<V>-<arch>.tar.zst   the proot rootfs
#   manifest.json               version, snapshot, sizes, SHA-256 (rootfs/manifest.py)
#   manifest.json.minisig       only with --sign (CI: the key comes from a secret; never commit it)
# Needs: mmdebstrap, zstd, python3, qemu-user-static + binfmt for foreign arches,
#        a current Debian keyring (rootfs/keyring.sh), minisign for --sign
#        (password in BURROW_MINISIGN_PASSWORD when the key has one).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
arch=arm64 profile=base snapshot="$(cat "$root/rootfs/SNAPSHOT")" out="$root/out/rootfs" sign="" version=""
debs=()
while [ $# -gt 0 ]; do
  case "$1" in
    --arch) arch="$2"; shift 2 ;;
    --profile) profile="$2"; shift 2 ;;
    --snapshot) snapshot="$2"; shift 2 ;;
    --version) version="$2"; shift 2 ;;
    --out) out="$2"; shift 2 ;;
    --sign) sign="$2"; shift 2 ;;
    --deb) debs+=("$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"); shift 2 ;;
    *) sed -n '2,15p' "$0" >&2; exit 2 ;;
  esac
done
case "$profile" in
  base) lists=("$root/rootfs/packages-base.txt") ;;
  full) lists=("$root/rootfs/packages-base.txt" "$root/rootfs/packages.txt") ;;
  *) echo "unknown profile $profile" >&2; exit 2 ;;
esac
version="${version:-$(echo "$snapshot" | cut -c1-8)-$profile}"
pkgs="$(cat "${lists[@]}" | sed 's/#.*//' | tr -s ' \n' '\n' | grep -v '^$' | sort -u | paste -sd, -)"
mirror="https://snapshot.debian.org/archive/debian/$snapshot"
export SOURCE_DATE_EPOCH="$(date -u -d "$(echo "$snapshot" | sed -E 's/(....)(..)(..)T(..)(..)(..)Z/\1-\2-\3 \4:\5:\6/')" +%s)"
mkdir -p "$out" "$root/build"
work="$(mktemp -d -p "$root/build" rootfs-work.XXXXXX)"; trap 'rm -rf "$work"' EXIT
rfs="$work/rootfs"
deb_hooks=()
if [ ${#debs[@]} -gt 0 ]; then
  # The hooks run in the builder container, which mounts the repository at the same path, so
  # a plain cp reaches the files.
  deb_hooks+=(--customize-hook="mkdir -p \"\$1/tmp/burrow-debs\" && cp ${debs[*]@Q} \"\$1/tmp/burrow-debs/\"" \
    --customize-hook='chroot "$1" sh -c "dpkg -i /tmp/burrow-debs/*.deb" && rm -r "$1/tmp/burrow-debs"')
fi
suites=("deb $mirror testing main")
pin_hooks=()
if [ "$profile" = full ]; then
  suites+=("deb $mirror experimental main")
  # After apt-get update, before --include is resolved.
  pin_hooks+=(--essential-hook="APT_CONFIG=\"\$MMDEBSTRAP_APT_CONFIG\" sh $root/rootfs/apt/pin-plasma-6.8.sh \"\$1/etc/apt/preferences.d/plasma-6-8.pref\"")
fi

"$root/rootfs/mmdebstrap.sh" --quiet --variant=minbase --architectures="$arch" --include="$pkgs" \
  --keyring="$("$root/rootfs/keyring.sh")" \
  --aptopt='Acquire::Check-Valid-Until "false"' \
  --dpkgopt='path-exclude=/usr/share/doc/*' --dpkgopt='path-include=/usr/share/doc/*/copyright' \
  --dpkgopt='path-exclude=/usr/share/man/*' --dpkgopt='path-exclude=/usr/share/info/*' \
  --customize-hook='chroot "$1" sh -ec "
      echo C.UTF-8 UTF-8 > /etc/locale.gen; locale-gen >/dev/null
      useradd --uid 1000 --user-group --create-home --shell /bin/bash --groups sudo user
      echo \"user ALL=(ALL) NOPASSWD: ALL\" > /etc/sudoers.d/burrow; chmod 0440 /etc/sudoers.d/burrow
      echo burrow > /etc/hostname
      printf \"127.0.0.1 localhost burrow\n::1 localhost ip6-localhost\n\" > /etc/hosts
    "' \
  "${pin_hooks[@]}" \
  --customize-hook="printf '%s\\n' ${suites[*]@Q} > \"\$1/etc/apt/sources.list\"; rm -f \"\$1/etc/apt/sources.list.d/\"*" \
  "${deb_hooks[@]}" \
  --customize-hook='rm -rf "$1"/var/lib/apt/lists/* "$1"/var/cache/apt/*.bin "$1"/var/log/*.log "$1"/etc/machine-id; : > "$1/etc/machine-id"' \
  testing "$rfs" "${suites[@]}"
"$root/rootfs/mmdebstrap.sh" --chown-to-caller "$rfs"

# Image overlay (defaults, /usr/lib/burrow); grows with burrow-guest in M3.
[ -d "$root/rootfs/overlay" ] && cp -a "$root/rootfs/overlay/." "$rfs/"

# The image's setuid programs (sudo) need their bits in the tarball: the installer turns them
# into proot's setid list (ADR-0011). A non-root build once lost them in --chown-to-caller.
if [ -e "$rfs/usr/bin/sudo" ] && [ ! -u "$rfs/usr/bin/sudo" ]; then
  echo "error: $rfs/usr/bin/sudo lost its setuid bit" >&2; exit 1
fi

name="rootfs-$version-$arch.tar.zst"
tar --sort=name --numeric-owner --owner=0 --group=0 --mtime="@$SOURCE_DATE_EPOCH" --clamp-mtime \
    --pax-option=exthdr.name=%d/PaxHeaders/%f,delete=atime,delete=ctime \
    -C "$rfs" -cf - . | zstd -q -19 --long=27 -T0 -o "$out/$name" -f
python3 "$root/rootfs/manifest.py" --version "$version" --snapshot "$snapshot" \
  --artifact rootfs "$out/$name" > "$out/manifest.json"
if [ -n "$sign" ]; then
  # A password-protected key reads its password from BURROW_MINISIGN_PASSWORD (a CI secret).
  printf '%s\n' "${BURROW_MINISIGN_PASSWORD:-}" | minisign -S -s "$sign" -m "$out/manifest.json" \
    -x "$out/manifest.json.minisig" -t "burrow image $version ($arch, snapshot $snapshot)"
fi
echo "$out/$name: $(du -h "$out/$name" | cut -f1) compressed, $(du -sh "$rfs" | cut -f1) unpacked; $(echo "$pkgs" | tr ',' '\n' | wc -l) requested packages, $(dpkg-query --admindir="$rfs/var/lib/dpkg" -f '.\n' -W | wc -l) installed"
