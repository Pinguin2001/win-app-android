#!/usr/bin/env python3
"""Compute which syscalls Android's app seccomp filter traps (SIGSYS), and check
that Burrow's reviewed policy covers each one.

Inputs (vendored, see third_party/bionic-seccomp/README.md):
  third_party/bionic-seccomp/<api>/{SYSCALLS,SECCOMP_*}.TXT
  third_party/bionic-seccomp/syscalls-<arch>.tsv
  third_party/proot/src/tracee/seccomp.c       (which syscalls proot emulates)
  ci/sigsys-policy.tsv                         (Burrow's reviewed decision per syscall)

Commands:
  check                      fail if an arm64 blocked syscall (any API level) has no policy entry,
                             or if a policy entry contradicts proot's handler
  report                     markdown table for docs/spikes/SPIKE-2
  emit-c --arch A --api N    C header with the blocked syscall numbers (N may be 'all' = union)
"""
import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SECCOMP_DIR = ROOT / "third_party" / "bionic-seccomp"
PROOT_SECCOMP_C = ROOT / "third_party" / "proot" / "src" / "tracee" / "seccomp.c"
POLICY_TSV = ROOT / "ci" / "sigsys-policy.tsv"
APIS = ["35", "36", "main"]
ARCHES = ["arm64", "x86_64"]

# One SYSCALLS.TXT-style line (params may contain parentheses):
#   ret func[|alias...][:syscall_name[:socketcall]](params) arch_list
ARCH_GROUPS = {"arm64": {"all", "lp64", "arm64"}, "x86_64": {"all", "lp64", "x86_64"}}


def parse_bionic_list(path: Path, arch: str) -> set:
    """Syscall names a bionic list declares for `arch` (the kernel name, not the libc wrapper)."""
    names = set()
    for raw in path.read_text().splitlines():
        line = raw.split("#", 1)[0].strip()
        if not line:
            continue
        head, _, arch_field = line.rpartition(")")
        decl = head.split("(", 1)[0].split()
        if "(" not in head or not decl or not arch_field.strip():
            raise SystemExit(f"{path}: cannot parse line: {raw!r}")
        arches = set(arch_field.strip().split(","))
        if not arches & ARCH_GROUPS[arch]:
            continue
        parts = decl[-1].lstrip("*").split(":")
        func = parts[0].split("|")[0]
        names.add(parts[1] if len(parts) > 1 and parts[1] else func)
    return names


def kernel_table(arch: str) -> dict:
    table = {}
    for line in (SECCOMP_DIR / f"syscalls-{arch}.tsv").read_text().splitlines():
        nr, name = line.split("\t")
        table[name] = int(nr)
    return table


def allowed(api: str, arch: str) -> set:
    d = SECCOMP_DIR / api
    base = parse_bionic_list(d / "SYSCALLS.TXT", arch)
    block = parse_bionic_list(d / "SECCOMP_BLOCKLIST_APP.TXT", arch) | parse_bionic_list(d / "SECCOMP_BLOCKLIST_COMMON.TXT", arch)
    allow = parse_bionic_list(d / "SECCOMP_ALLOWLIST_APP.TXT", arch) | parse_bionic_list(d / "SECCOMP_ALLOWLIST_COMMON.TXT", arch)
    return (base - block) | allow


def blocked(api: str, arch: str) -> dict:
    """name -> nr of every kernel syscall the app filter traps."""
    ok = allowed(api, arch)
    return {n: nr for n, nr in kernel_table(arch).items() if n not in ok}


def proot_emulated() -> set:
    return set(re.findall(r"case PR_(\w+):", PROOT_SECCOMP_C.read_text()))


def load_policy() -> dict:
    policy = {}
    for raw in POLICY_TSV.read_text().splitlines():
        if not raw.strip() or raw.startswith("#"):
            continue
        name, klass, *note = raw.split("\t")
        policy[name] = (klass, note[0] if note else "")
    return policy


VALID = {"EMULATED", "ENOSYS", "UNUSED"}  # plus "EXT:<proot extension>"
EXT_DIR = ROOT / "third_party" / "proot" / "src" / "extension"


def ext_handles(ext: str, name: str) -> bool:
    return any(re.search(rf"\bPR_{name}\b", f.read_text()) for f in (EXT_DIR / ext).glob("*.c"))


def cmd_check() -> int:
    policy, emu, errors = load_policy(), proot_emulated(), []
    needed = set()
    for api in APIS:
        needed |= set(blocked(api, "arm64"))
    for name in sorted(needed):
        if name not in policy:
            errors.append(f"blocked on arm64 but no entry in {POLICY_TSV.name}: {name}")
            continue
        klass = policy[name][0]
        if klass.startswith("EXT:"):
            if not ext_handles(klass[4:], name):
                errors.append(f"{name}: policy says {klass} but that extension never mentions PR_{name}")
            continue
        if klass not in VALID:
            errors.append(f"{name}: unknown policy class {klass}")
        if klass == "EMULATED" and name not in emu:
            errors.append(f"{name}: policy says EMULATED but proot has no case PR_{name}")
        if klass != "EMULATED" and name in emu:
            errors.append(f"{name}: proot emulates it; policy must say EMULATED (is {klass})")
    for e in errors:
        print("ERROR:", e, file=sys.stderr)
    print(f"checked {len(needed)} arm64-blocked syscalls across API {', '.join(APIS)}: {len(errors)} error(s)")
    return 1 if errors else 0


def cmd_report() -> int:
    policy = load_policy()
    sets = {api: blocked(api, "arm64") for api in APIS}
    names = sorted(set().union(*sets.values()), key=lambda n: kernel_table("arm64")[n])
    print("| nr | syscall | " + " | ".join(f"API {a}" for a in APIS) + " | Burrow policy | note |")
    print("|---|---|" + "---|" * len(APIS) + "---|---|")
    for n in names:
        cols = " | ".join("trap" if n in sets[a] else "" for a in APIS)
        klass, note = policy.get(n, ("**MISSING**", ""))
        print(f"| {kernel_table('arm64')[n]} | `{n}` | {cols} | {klass} | {note} |")
    return 0


def cmd_emit_c(arch: str, api: str) -> int:
    if api == "all":
        b = {}
        for level in APIS:
            b.update(blocked(level, arch))
    else:
        b = blocked(api, arch)
    print(f"/* Generated by ci/gen-sigsys-policy.py emit-c --arch {arch} --api {api}. Do not edit. */")
    print("#pragma once")
    print("struct burrow_blocked_syscall { int nr; const char *name; };")
    print("static const struct burrow_blocked_syscall burrow_blocked_syscalls[] = {")
    for name, nr in sorted(b.items(), key=lambda x: x[1]):
        print(f'\t{{ {nr}, "{name}" }},')
    print("};")
    print(f"#define BURROW_BLOCKED_COUNT {len(b)}")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("check")
    sub.add_parser("report")
    e = sub.add_parser("emit-c")
    e.add_argument("--arch", choices=ARCHES, required=True)
    e.add_argument("--api", choices=APIS + ["all"], required=True, help="'all' = union over API levels")
    a = ap.parse_args()
    if a.cmd == "check":
        return cmd_check()
    if a.cmd == "report":
        return cmd_report()
    return cmd_emit_c(a.arch, a.api)


if __name__ == "__main__":
    sys.exit(main())
