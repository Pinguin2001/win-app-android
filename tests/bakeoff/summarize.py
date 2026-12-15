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
def f(x, unit=""): return "—" if x is None else f"{x:.2f}{unit}"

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

def kwin_minor(d):
    m = re.search(r"(?:\d+:)?6\.(\d+)", sizes.get(d, ("",))[0])
    return int(m.group(1)) if m else None

def runs(d, mode, prefix):
    p = res / f"{prefix}-{d}-{mode}.txt"
    if not p.exists(): return []
    return [j for j in (json.loads(l) for l in p.read_text().splitlines() if l.startswith("{"))
            if j.get("label", "").startswith("run")]

def sysc(name):
    p = res / name
    if not p.exists(): return None, {}
    calls, tot = {}, None
    for line in p.read_text().splitlines():
        m = re.match(r"\s*[\d.]+\s+[\d.]+\s+\d+\s+(\d+)\s+(?:\d+\s+)?(\w+)$", line)
        if m:
            if m.group(2) == "total": tot = int(m.group(1))
            else: calls[m.group(2)] = int(m.group(1))
    return tot, calls

def workload(title, prefix, sysfile, needs_qpainter):
    print(f"| **{title}** | " + " | ".join("" for _ in D) + " |")
    invalid = {d for d in D if needs_qpainter and (kwin_minor(d) or 0) >= 8}
    for mode in ("native", "proot"):
        for key, label in (("ready_s", "ready, wall s"), ("cpu_s", "ready, CPU s")):
            vals = []
            for d in D:
                if d in invalid: vals.append("n/a: KWin 6.8 has no QPainter"); continue
                r = runs(d, mode, prefix); xs = [j[key] for j in r if key in j]
                tag = "" if len(xs) == len(r) and r else f" ({len(xs)}/{len(r)} ok)"
                vals.append(f(med(xs)) + tag)
            print(f"| {mode}: {label} (median) | " + " | ".join(vals) + " |")
    ov = []
    for d in D:
        n = med([j["cpu_s"] for j in runs(d, "native", prefix) if "cpu_s" in j])
        p = med([j["cpu_s"] for j in runs(d, "proot", prefix) if "cpu_s" in j])
        ov.append("—" if d in invalid or not (n and p) else f"{p / n:.2f}×")
    print("| proot CPU overhead (proot / native) | " + " | ".join(ov) + " |")
    tc = {d: (None, {}) if d in invalid else sysc(sysfile.format(d=d)) for d in D}
    print("| path syscalls during startup (native, strace) | " + " | ".join(str(tc[d][0] or "—") for d in D) + " |")
    names = sorted({n for d in D for n in tc[d][1]}, key=lambda n: -max(tc[d][1].get(n, 0) for d in D))[:6]
    for n in names:
        print(f"| &nbsp;&nbsp;{n} | " + " | ".join(str(tc[d][1].get(n, 0)) for d in D) + " |")

workload("Plasma session (nested KWin + plasmashell)", "session", "syscalls-{d}.txt", True)
workload("Apps (Konsole + Dolphin + Kate on the host, no KWin)", "apps", "apps-syscalls-{d}.txt", False)

# Patched KWin 6.8 (ci/build-kwin.sh, ADR-0005) against the Debian 6.7 QPainter baseline.
cols = [("Debian KWin 6.7, QPainter", "session-debian-{m}.txt", "scale-debian.txt"),
        ("Arch KWin 6.8 patched, GL on llvmpipe", "session-arch-{m}-gl-llvmpipe.txt", "scale-arch-gl-llvmpipe.txt"),
        ("Arch KWin 6.8 patched, GL on Zink/lavapipe", "session-arch-{m}-gl-zink.txt", "scale-arch-gl-zink.txt")]
if any((res / c[1].format(m="native")).exists() for c in cols[1:]):
    def runs_f(name):
        p = res / name
        if not p.exists(): return []
        return [j for j in (json.loads(l) for l in p.read_text().splitlines() if l.startswith("{"))
                if j.get("label", "").startswith("run")]
    print("\n| Plasma session | " + " | ".join(c[0] for c in cols) + " |\n|---|" + "---|" * len(cols))
    for m in ("native", "proot"):
        for key, label in (("ready_s", "ready, wall s"), ("cpu_s", "ready, CPU s")):
            vals = []
            for c in cols:
                r = runs_f(c[1].format(m=m)); xs = [j[key] for j in r if key in j]
                vals.append(f(med(xs)) + ("" if r and len(xs) == len(r) else f" ({len(xs)}/{len(r)} ok)"))
            print(f"| {m}: {label} (median) | " + " | ".join(vals) + " |")
    def scale_f(name):
        p = res / name
        if not p.exists(): return "—"
        t = p.read_text(); out = []
        for blk in t.split("##### ")[1:]:
            S = float(re.search(r"S=([\d.]+)", blk).group(1))
            m_ = re.search(r"start .*?width: (\d+) px.*?logical_width: (\d+)", blk)
            good = bool(m_) and "kwin alive" in blk and abs(int(m_.group(1)) / S - int(m_.group(2))) <= 1 and int(m_.group(1)) >= 2550
            out.append(f"{S}:{'ok' if good else 'FAIL'}")
        return " ".join(out)
    print("| fractional scale (1.5, 1.75) | " + " | ".join(scale_f(c[2]) for c in cols) + " |")
    def steady_f(name, key):
        p = res / name
        if not p.exists(): return "—"
        xs = [json.loads(l)[key] for l in p.read_text().splitlines() if l.startswith("{")]
        return f"{med(xs):.1f} %" if xs else "—"
    # Patched-KWin runs use shm overlay layers by default (patch 0002); "-nooverlay" sets
    # BURROW_KWIN_SHM_OVERLAYS=0, "-s1.5" runs the host output at scale 1.5.
    for suffix, label in (("", "steady scrolling Konsole: KWin CPU (% of a core, median)"),
                          ("-nooverlay", "&nbsp;&nbsp;same, overlays off (KWin composites + reads back)"),
                          ("-s1.5", "&nbsp;&nbsp;same, scale 1.5")):
        sfiles = [f"steady-debian{suffix}.txt", f"steady-arch-gl-llvmpipe{suffix}.txt", f"steady-arch-gl-zink{suffix}.txt"]
        for key, what in (("kwin_cpu_pct", label), ("host_cpu_pct", "&nbsp;&nbsp;&nbsp;&nbsp;host (sway, pixman) CPU")):
            row = [steady_f(n, key) for n in sfiles]
            if any(v != "—" for v in row):
                print(f"| {what} | " + " | ".join(row) + " |")
