#!/usr/bin/env python3
"""Summarize build/bakeoff/results into a markdown report (stdout)."""
import json, re, statistics, sys
from pathlib import Path

res = Path(sys.argv[1]); D = ["debian", "alpine", "arch"]

def runs(d, mode):
    p = res / f"session-{d}-{mode}.txt"
    if not p.exists(): return []
    out = []
    for line in p.read_text().splitlines():
        if line.startswith("{"):
            j = json.loads(line)
            if j.get("label", "").startswith("run"): out.append(j)
    return out

def med(xs): return statistics.median(xs) if xs else None
def f(x, unit=""): return "—" if x is None else f"{x:.1f}{unit}"

print("| | " + " | ".join(D) + " |\n|---|" + "---|" * len(D))
sizes = {}
if (res / "sizes.tsv").exists():
    for line in (res / "sizes.tsv").read_text().splitlines()[1:]:
        d, kv, raw, z = line.split("\t"); sizes[d] = (kv, int(raw), int(z))
print("| KWin | " + " | ".join(sizes.get(d, ("?",))[0] for d in D) + " |")
print("| rootfs installed (MiB, x86_64) | " + " | ".join(str(sizes[d][1]) if d in sizes else "—" for d in D) + " |")
print("| rootfs zstd -19 (MiB) | " + " | ".join(str(sizes[d][2]) if d in sizes else "—" for d in D) + " |")

def scale_ok(d):
    p = res / f"scale-{d}.txt"
    if not p.exists(): return "—"
    t = p.read_text(); ok = []
    for blk in t.split("##### ")[1:]:
        S = float(re.search(r"S=([\d.]+)", blk).group(1))
        m = re.search(r"start .*?width: (\d+) px.*?logical_width: (\d+)", blk)
        alive = "kwin alive" in blk
        good = bool(m) and alive and abs(int(m.group(1)) / S - int(m.group(2))) <= 1 and int(m.group(1)) >= 2550
        ok.append(f"{S}:{'ok' if good else 'FAIL'}")
    return " ".join(ok)
print("| fractional scale (1.5, 1.75) | " + " | ".join(scale_ok(d) for d in D) + " |")

for mode in ("native", "proot"):
    for key, label in (("ready_s", "session ready, wall s"), ("cpu_s", "session ready, CPU s")):
        vals = []
        for d in D:
            r = runs(d, mode); xs = [j[key] for j in r if key in j]
            tag = "" if len(xs) == len(r) and r else f" ({len(xs)}/{len(r)} ok)"
            vals.append(f(med(xs)) + tag)
        print(f"| {mode}: {label} (median) | " + " | ".join(vals) + " |")
ov = []
for d in D:
    n = med([j["cpu_s"] for j in runs(d, "native") if "cpu_s" in j]); p = med([j["cpu_s"] for j in runs(d, "proot") if "cpu_s" in j])
    ov.append(f"{p / n:.2f}×" if n and p else "—")
print("| proot CPU overhead (proot / native) | " + " | ".join(ov) + " |")

def sysc(d):
    p = res / f"syscalls-{d}.txt"
    if not p.exists(): return None, {}
    calls, tot = {}, None
    for line in p.read_text().splitlines():
        m = re.match(r"\s*[\d.]+\s+[\d.]+\s+\d+\s+(\d+)\s+(?:\d+\s+)?(\w+)$", line)
        if m:
            if m.group(2) == "total": tot = int(m.group(1))
            else: calls[m.group(2)] = int(m.group(1))
    return tot, calls
tc = {d: sysc(d) for d in D}
print("| path syscalls during startup (native, strace) | " + " | ".join(str(tc[d][0] or "—") for d in D) + " |")
names = sorted({n for d in D for n in tc[d][1]}, key=lambda n: -max(tc[d][1].get(n, 0) for d in D))[:8]
for n in names:
    print(f"| &nbsp;&nbsp;{n} | " + " | ".join(str(tc[d][1].get(n, 0)) for d in D) + " |")
