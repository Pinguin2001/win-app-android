#!/usr/bin/env python3
"""Scan .deb packages (or an extracted rootfs) for ELF files whose PT_LOAD segments
are aligned below a page size. Such files cannot be mapped on kernels with that page
size, e.g. the 16 KB-page kernels of the Pixel 8+ developer option (SPEC §4, SPIKE-5).

Usage:
  check-guest-elf-align.py --debs DIR [--min 0x4000] [--json out.json]
  check-guest-elf-align.py --root DIR [--min 0x4000]
Exit status 1 if any offending ELF file is found.
"""
import argparse
import io
import json
import os
import struct
import subprocess
import sys
import tarfile
from collections import defaultdict

PT_LOAD = 1


def load_aligns(data: bytes):
    """Return the p_align values of PT_LOAD segments, or None if not a 64-bit ELF."""
    if len(data) < 64 or data[:4] != b"\x7fELF" or data[4] != 2:  # ELFCLASS64 only
        return None
    endian = "<" if data[5] == 1 else ">"
    e_type = struct.unpack_from(endian + "H", data, 16)[0]
    if e_type not in (2, 3):  # ET_EXEC, ET_DYN
        return None
    e_phoff = struct.unpack_from(endian + "Q", data, 32)[0]
    e_phentsize, e_phnum = struct.unpack_from(endian + "HH", data, 54)
    aligns = []
    for i in range(e_phnum):
        off = e_phoff + i * e_phentsize
        if off + 56 > len(data):
            return None
        p_type = struct.unpack_from(endian + "I", data, off)[0]
        if p_type == PT_LOAD:
            aligns.append(struct.unpack_from(endian + "Q", data, off + 48)[0])
    return aligns


def deb_members(path):
    """Yield (name, bytes) for regular files in a .deb's data archive (via dpkg-deb --fsys-tarfile)."""
    tar_bytes = subprocess.run(["dpkg-deb", "--fsys-tarfile", path], check=True, capture_output=True).stdout
    with tarfile.open(fileobj=io.BytesIO(tar_bytes)) as t:
        for m in t:
            if m.isfile() and m.size >= 64:
                f = t.extractfile(m)
                head = f.read(4)
                if head == b"\x7fELF":
                    yield m.name, head + f.read()


def root_members(root):
    for dirpath, _, files in os.walk(root):
        for fn in files:
            p = os.path.join(dirpath, fn)
            if os.path.islink(p) or not os.path.isfile(p):
                continue
            with open(p, "rb") as f:
                if f.read(4) == b"\x7fELF":
                    f.seek(0)
                    yield os.path.relpath(p, root), f.read()


def main():
    ap = argparse.ArgumentParser()
    src = ap.add_mutually_exclusive_group(required=True)
    src.add_argument("--debs")
    src.add_argument("--root")
    ap.add_argument("--min", default="0x4000", help="minimum PT_LOAD alignment (default 16 KiB)")
    ap.add_argument("--json")
    a = ap.parse_args()
    minimum = int(a.min, 0)

    offenders = defaultdict(list)  # package -> [(file, min_align)]
    hist = defaultdict(int)
    total = 0
    if a.debs:
        sources = [(fn.split("_")[0], deb_members(os.path.join(a.debs, fn)))
                   for fn in sorted(os.listdir(a.debs)) if fn.endswith(".deb")]
    else:
        sources = [("(rootfs)", root_members(a.root))]
    for pkg, members in sources:
        for name, data in members:
            aligns = load_aligns(data)
            if not aligns:
                continue
            total += 1
            lo = min(aligns)
            hist[lo] += 1
            if lo < minimum:
                offenders[pkg].append((name, lo))

    print(f"ELF files scanned: {total}")
    print("min PT_LOAD alignment histogram: " + ", ".join(f"{k:#x}: {v}" for k, v in sorted(hist.items())))
    print(f"packages with ELF files aligned below {minimum:#x}: {len(offenders)}")
    for pkg, files in sorted(offenders.items()):
        print(f"  {pkg}: {len(files)} file(s), e.g. {files[0][0]} (align {files[0][1]:#x})")
    if a.json:
        with open(a.json, "w") as f:
            json.dump({"total": total, "histogram": {hex(k): v for k, v in hist.items()},
                       "offenders": {k: [[n, hex(al)] for n, al in v] for k, v in offenders.items()}}, f, indent=1)
    return 1 if offenders else 0


if __name__ == "__main__":
    sys.exit(main())
