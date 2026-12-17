//! Freezing a hidden session (SPEC §6.13): after the desktop has been hidden for a while the
//! host stops the proot process and every guest process under it with `SIGSTOP`, and
//! continues them with `SIGCONT` when the desktop is shown again (or before it is stopped).
//!
//! The guest processes are proot's descendants by their real parent (ptrace does not change
//! it), found in `/proc`. Android lets an app see its own processes there. Guest processes
//! may start new sessions and process groups, so a process-group signal would miss some.
//!
//! Order matters under ptrace. proot is stopped first, so it does not see its tracees'
//! stops while it is still running. Then every *thread* of every guest process gets its own
//! `SIGSTOP` (`tgkill`): a traced thread that takes a `SIGSTOP` waits in a tracing stop for
//! proot, but its process's other threads would keep running, because the group stop only
//! starts once the tracer passes the signal on. When the session is continued, the guest
//! processes come first and proot last; proot then handles their pending `SIGSTOP` stops and
//! lets them run on (without `PTRACE_SEIZE` a group stop does not hold under ptrace). A last
//! pass continues any process that is still in a job-control stop.

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::thread;
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process};

/// `(ppid, state)` from the text of `/proc/<pid>/stat`. The command name is in parentheses
/// and may itself contain spaces and parentheses, so the fields after it are found from the
/// last `)`.
fn parse_stat(stat: &str) -> Option<(i32, char)> {
    let rest = &stat[stat.rfind(')')? + 1..];
    let mut fields = rest.split_whitespace();
    let state = fields.next()?.chars().next()?;
    let ppid = fields.next()?.parse().ok()?;
    Some((ppid, state))
}

fn read_stat(proc_root: &Path, pid: i32) -> Option<(i32, char)> {
    parse_stat(&std::fs::read_to_string(proc_root.join(pid.to_string()).join("stat")).ok()?)
}

/// The processes under `root` (children, grandchildren, ...), not `root` itself.
pub fn descendants(proc_root: &Path, root: i32) -> Vec<i32> {
    let Ok(entries) = std::fs::read_dir(proc_root) else {
        return Vec::new();
    };
    let mut children: HashMap<i32, Vec<i32>> = HashMap::new();
    for e in entries.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else {
            continue;
        };
        if let Some((ppid, _)) = read_stat(proc_root, pid) {
            children.entry(ppid).or_default().push(pid);
        }
    }
    let mut out = Vec::new();
    let mut todo = vec![root];
    while let Some(p) = todo.pop() {
        if let Some(c) = children.get(&p) {
            out.extend_from_slice(c);
            todo.extend_from_slice(c);
        }
    }
    out
}

fn signal(pid: i32, sig: Signal) -> io::Result<()> {
    let pid = Pid::from_raw(pid).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    kill_process(pid, sig).map_err(io::Error::from)
}

/// The thread ids of process `pid`.
fn threads(proc_root: &Path, pid: i32) -> Vec<i32> {
    std::fs::read_dir(proc_root.join(pid.to_string()).join("task"))
        .map(|d| {
            d.flatten()
                .filter_map(|e| e.file_name().to_str()?.parse().ok())
                .collect()
        })
        .unwrap_or_default()
}

/// Stops `root` (proot) and every thread of every process under it. Returns how many guest
/// processes were stopped. A process that exits meanwhile is skipped. A second pass catches
/// children and threads created while the first pass ran.
pub fn freeze(proc_root: &Path, root: i32) -> io::Result<usize> {
    signal(root, Signal::STOP)?;
    let mut processes = std::collections::HashSet::new();
    let mut stopped = std::collections::HashSet::new();
    for _ in 0..2 {
        for pid in descendants(proc_root, root) {
            processes.insert(pid);
            for tid in threads(proc_root, pid) {
                if stopped.insert(tid) {
                    let _ = crate::sys::tgkill(pid, tid, libc::SIGSTOP);
                }
            }
        }
    }
    Ok(processes.len())
}

/// Continues every process under `root`, then `root`. Returns how many guest processes were
/// continued. If one is still in a job-control stop (`T`) shortly afterwards, it is
/// continued again.
pub fn thaw(proc_root: &Path, root: i32) -> io::Result<usize> {
    let guests = descendants(proc_root, root);
    for &pid in &guests {
        let _ = signal(pid, Signal::CONT);
    }
    signal(root, Signal::CONT)?;
    for _ in 0..5 {
        thread::sleep(Duration::from_millis(40));
        let still: Vec<i32> = descendants(proc_root, root)
            .into_iter()
            .filter(|&p| read_stat(proc_root, p).is_some_and(|(_, s)| s == 'T'))
            .collect();
        if still.is_empty() {
            break;
        }
        for pid in still {
            let _ = signal(pid, Signal::CONT);
        }
    }
    Ok(guests.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command};

    #[test]
    fn stat_fields_after_a_command_name_with_spaces_and_parentheses() {
        assert_eq!(
            parse_stat("4242 (a) b (c) S 17 4242 4242 0 -1"),
            Some((17, 'S'))
        );
        assert_eq!(
            parse_stat("1 (systemd) T 0 1 1 0 -1 4194560"),
            Some((0, 'T'))
        );
        assert_eq!(parse_stat("garbage"), None);
    }

    fn state(pid: i32) -> char {
        read_stat(Path::new("/proc"), pid).map_or('?', |(_, s)| s)
    }

    /// A shell with two background children and one grandchild.
    fn tree() -> Child {
        Command::new("sh")
            .args([
                "-c",
                "sleep 30 & sh -c 'sleep 30 & wait' & echo ready; wait",
            ])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("sh")
    }

    fn wait_for_descendants(root: i32, n: usize) -> Vec<i32> {
        for _ in 0..100 {
            let d = descendants(Path::new("/proc"), root);
            if d.len() >= n {
                return d;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("fewer than {n} descendants of {root}");
    }

    #[test]
    fn descendants_include_grandchildren_but_not_the_root() {
        let mut sh = tree();
        let root = sh.id() as i32;
        let d = wait_for_descendants(root, 3);
        assert!(!d.contains(&root));
        assert_eq!(d.len(), 3, "sleep, sh, its sleep: {d:?}");
        let _ = signal(root, Signal::KILL);
        for p in d {
            let _ = signal(p, Signal::KILL);
        }
        let _ = sh.wait();
    }

    #[test]
    fn freeze_stops_the_whole_tree_and_thaw_continues_it() {
        let mut sh = tree();
        let root = sh.id() as i32;
        let d = wait_for_descendants(root, 3);

        assert_eq!(freeze(Path::new("/proc"), root).expect("freeze"), 3);
        thread::sleep(Duration::from_millis(50));
        assert_eq!(state(root), 'T');
        for &p in &d {
            assert_eq!(state(p), 'T', "pid {p} not stopped");
        }

        assert_eq!(thaw(Path::new("/proc"), root).expect("thaw"), 3);
        thread::sleep(Duration::from_millis(50));
        assert_ne!(state(root), 'T');
        for &p in &d {
            assert_ne!(state(p), 'T', "pid {p} still stopped");
        }

        let _ = signal(root, Signal::KILL);
        for p in d {
            let _ = signal(p, Signal::KILL);
        }
        let _ = sh.wait();
    }

    /// The sum of utime + stime of every process under `root`, in clock ticks.
    fn cpu_ticks(root: i32) -> u64 {
        descendants(Path::new("/proc"), root)
            .into_iter()
            .filter_map(|p| {
                let s = std::fs::read_to_string(format!("/proc/{p}/stat")).ok()?;
                let f: Vec<&str> = s[s.rfind(')')? + 2..].split_whitespace().collect();
                Some(f[11].parse::<u64>().ok()? + f[12].parse::<u64>().ok()?)
            })
            .sum()
    }

    #[test]
    fn freeze_stops_every_thread_of_a_busy_multithreaded_process() {
        // A spinning interpreter thread in a child. Not traced here: the traced case (where a
        // process-directed SIGSTOP would stop only one thread, see the module comment) is
        // checked under proot by ci/plasma-proot-sim.sh.
        let mut sh = Command::new("sh")
            .args(["-c", "python3 -c 'import threading\nwhile 1: pass' & wait"])
            .spawn()
            .expect("sh");
        let root = sh.id() as i32;
        let mut spinner = 0;
        for _ in 0..100 {
            if let Some(&p) = descendants(Path::new("/proc"), root).first() {
                spinner = p;
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert_ne!(spinner, 0);
        thread::sleep(Duration::from_millis(200));
        freeze(Path::new("/proc"), root).expect("freeze");
        thread::sleep(Duration::from_millis(100));
        let t1 = cpu_ticks(root);
        thread::sleep(Duration::from_millis(500));
        assert_eq!(cpu_ticks(root), t1, "a frozen process used CPU");
        thaw(Path::new("/proc"), root).expect("thaw");
        thread::sleep(Duration::from_millis(500));
        assert!(cpu_ticks(root) > t1, "the thawed process does not run");
        let _ = signal(spinner, Signal::KILL);
        let _ = signal(root, Signal::KILL);
        let _ = sh.wait();
    }

    #[test]
    fn freezing_a_process_that_is_gone_fails() {
        let mut c = Command::new("true").spawn().expect("true");
        let pid = c.id() as i32;
        c.wait().expect("wait");
        assert!(freeze(Path::new("/proc"), pid).is_err());
    }
}
