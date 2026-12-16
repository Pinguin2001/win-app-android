#!/usr/bin/env python3
"""Screenshot checks for the Plasma tests (devhost writes RGBA PNGs with filter 0 only).
    png-stats.py edge PNG X0 Y0 X1 Y1   -> "fraction row": strongest horizontal edge in the rectangle
    png-stats.py diff A.png B.png X0 Y0 X1 Y1 -> fraction of pixels that differ
"""
import struct, sys, zlib
def load(path):
    data = open(path, "rb").read()
    w, h = struct.unpack(">II", data[16:24]); pos = 8; idat = b""
    while pos < len(data):
        n, = struct.unpack(">I", data[pos:pos+4]); kind = data[pos+4:pos+8]
        if kind == b"IDAT": idat += data[pos+8:pos+8+n]
        pos += 12 + n
    raw = zlib.decompress(idat); stride = w * 4 + 1   # devhost writes filter 0 only
    return w, h, lambda x, y: raw[y*stride + 1 + x*4: y*stride + 1 + x*4 + 3]
mode = sys.argv[1]
if mode == "edge":                # "fraction row": strongest horizontal edge in a rectangle
    w, h, px = load(sys.argv[2]); x0, y0, x1, y1 = map(int, sys.argv[3:7])
    lum = lambda x, y: sum(px(x, y)) / 3
    xs = range(x0, x1, 4); best = (0.0, 0)
    for y in range(y0 + 1, y1):
        f = sum(abs(lum(x, y) - lum(x, y - 1)) > 12 for x in xs) / len(xs)
        best = max(best, (f, y))
    print(f"{best[0]:.3f} {best[1]}")
else:                             # fraction of pixels that differ between two shots
    _, _, a = load(sys.argv[2]); _, _, b = load(sys.argv[3]); x0, y0, x1, y1 = map(int, sys.argv[4:8])
    n = d = 0
    for y in range(y0, y1, 2):
        for x in range(x0, x1, 2):
            n += 1; d += sum(abs(i - j) for i, j in zip(a(x, y), b(x, y))) > 30
    print(f"{d / n:.3f}")
