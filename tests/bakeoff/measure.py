#!/usr/bin/env python3
"""Run a session command and report wall time and container CPU until it goes quiet.

Ready = the first QUIET_S window after plasmashell was exec'd (marker file) in which the
whole container used < QUIET_CPU of CPU time (cgroup accounting, so exited helpers count).
Prints one JSON line. Then kills the session and every process left in the guest root.
"""
import argparse, json, os, signal, subprocess, sys, time

QUIET_S, QUIET_CPU, TICK = 3.0, 0.09, 0.1   # 3 s with < 3 % of one CPU

def cpu_usec():
    """Container CPU time: cgroup v2 cpu.stat, or cgroup v1 cpuacct.usage (ns)."""
    try:
        with open("/sys/fs/cgroup/cpu.stat") as f:
            for line in f:
                k, v = line.split()
                if k == "usage_usec":
                    return int(v)
    except FileNotFoundError:
        pass
    with open("/sys/fs/cgroup/cpuacct/cpuacct.usage") as f:
        return int(f.read()) // 1000

def all_pids():
    return [int(p) for p in os.listdir("/proc") if p.isdigit()]

def guest_pids(root):
    me = os.getpid()
    for p in os.listdir("/proc"):
        if not p.isdigit() or int(p) in (1, me):
            continue
        try:
            if os.readlink(f"/proc/{p}/root") == root:
                yield int(p)
        except OSError:
            pass

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", required=True)
    ap.add_argument("--timeout", type=float, default=180)
    ap.add_argument("--fixed", type=float, help="no quiet detection: run this long, then stop")
    ap.add_argument("--sigint-first", action="store_true", help="stop with SIGINT (lets strace print)")
    ap.add_argument("--label", default="run")
    ap.add_argument("--shot"); ap.add_argument("--host")
    ap.add_argument("cmd", nargs=argparse.REMAINDER)
    a = ap.parse_args()
    cmd = a.cmd[1:] if a.cmd and a.cmd[0] == "--" else a.cmd
    for f in ("/tmp/marker.plasma", "/tmp/xdg/kwin-0"):
        try: os.unlink(f)
        except FileNotFoundError: pass
    before = set(all_pids())
    t0, c0 = time.monotonic(), cpu_usec()
    p = subprocess.Popen(cmd, start_new_session=True)
    hist, res = [], {"label": a.label}
    while True:
        time.sleep(TICK)
        t, c = time.monotonic() - t0, cpu_usec() - c0
        hist.append((t, c))
        if "kwin_socket_s" not in res and os.path.exists("/tmp/xdg/kwin-0"):
            res["kwin_socket_s"] = round(t, 2)
        if "plasma_exec_s" not in res and os.path.exists("/tmp/marker.plasma"):
            res["plasma_exec_s"] = round(t, 2)
        if p.poll() is not None:
            res["exited"] = p.returncode; break
        if a.fixed:
            if t >= a.fixed: break
            continue
        if "plasma_exec_s" in res:
            old = [h for h in hist if h[0] <= t - QUIET_S and h[0] >= res["plasma_exec_s"]]
            if old and (c - old[-1][1]) / 1e6 < QUIET_CPU:
                res["ready_s"] = round(old[-1][0], 2); res["cpu_s"] = round(old[-1][1] / 1e6, 2); break
        if t > a.timeout:
            res["timeout"] = True; res["cpu_s_at_timeout"] = round(c / 1e6, 2); break
    if a.shot and "ready_s" in res:
        env = dict(os.environ, WAYLAND_DISPLAY=a.host, XDG_RUNTIME_DIR="/tmp/xdg")
        subprocess.run(["grim", a.shot], env=env, check=False)
    if a.sigint_first:
        # SIGINT to strace alone: it detaches from every tracee and writes its -c summary.
        # Signalling the whole group kills the tracees first and strace can be SIGKILLed mid-write.
        try: os.kill(p.pid, signal.SIGINT)
        except ProcessLookupError: pass
        try: p.wait(timeout=60)
        except subprocess.TimeoutExpired: pass
    try: os.killpg(p.pid, signal.SIGTERM)
    except ProcessLookupError: pass
    try: p.wait(timeout=10)
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL); p.wait()
    # Everything this run started: guest processes (chroot), and proot tracees, which keep "/"
    # as their root and can daemonize away from the process group (a stuck run must not leak
    # into the next one's CPU accounting).
    for pid in set(guest_pids(a.root)) | (set(all_pids()) - before - {os.getpid()}):
        try: os.kill(pid, signal.SIGKILL)
        except ProcessLookupError: pass
    time.sleep(1)
    print(json.dumps(res), flush=True)

if __name__ == "__main__":
    main()
