#!/usr/bin/env python3
"""Writes an image manifest.json (SPEC §6.5; parsed by burrow-runtime's image::Manifest).

    rootfs/manifest.py --version V --snapshot TS [--min-app-version N]
                       --artifact KIND FILE [--artifact KIND FILE ...] > manifest.json
"""
import argparse, hashlib, json, os, sys

p = argparse.ArgumentParser()
p.add_argument("--version", required=True)
p.add_argument("--snapshot", required=True)
p.add_argument("--min-app-version", type=int, default=1)
p.add_argument("--artifact", nargs=2, action="append", metavar=("KIND", "FILE"), required=True)
a = p.parse_args()

def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()

manifest = {
    "schema": 1,
    "version": a.version,
    "minAppVersion": a.min_app_version,
    "debianSnapshot": a.snapshot,
    "artifacts": [
        {"name": os.path.basename(f), "kind": kind, "size": os.path.getsize(f), "sha256": sha256(f)}
        for kind, f in a.artifact
    ],
}
json.dump(manifest, sys.stdout, indent=2)
sys.stdout.write("\n")
