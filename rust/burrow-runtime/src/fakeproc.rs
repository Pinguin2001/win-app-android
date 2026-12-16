//! Fake `/proc` files (SPEC §6.3). Android hides `/proc/stat`, `/proc/loadavg`, `/proc/vmstat`
//! and `/proc/version` from apps, and system monitors, `top` and Plasma's applets crash or
//! complain without them. The host writes plausible files into a directory that proot binds
//! over the real ones ([`crate::proot::FAKE_PROC_FILES`]) and refreshes them every 2 s.
//!
//! CPU counters are approximated from the app's own processes (same uid: the app, proot and
//! every guest process): their summed `utime + stime` is the busy time, spread evenly across
//! the CPUs; the rest of the wall time is idle. The load average follows that busy fraction.

use std::fmt::Write as _;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::proot::FAKE_PROC_FILES;

/// Clock ticks per second of `/proc` counters (`USER_HZ`).
pub const USER_HZ: u64 = 100;

/// One snapshot of what the files are computed from.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    /// Seconds since boot.
    pub uptime: f64,
    /// Seconds since the epoch, now.
    pub now_unix: u64,
    /// Summed `utime + stime` of the app's processes, in [`USER_HZ`] ticks.
    pub busy_ticks: u64,
    /// The app's processes, and the newest pid among them.
    pub processes: u32,
    pub last_pid: u32,
    /// `MemFree` in kB, if `/proc/meminfo` is readable.
    pub mem_free_kb: Option<u64>,
}

/// Renders the files from successive samples; keeps the counters monotonic.
#[derive(Debug)]
pub struct FakeProc {
    ncpu: u32,
    kernel_release: String,
    first: Option<Sample>,
    /// Busy ticks attributed so far (app ticks since the first sample) and idle ticks.
    busy: u64,
    idle: u64,
    last: Option<Sample>,
    load: [f64; 3],
}

impl FakeProc {
    pub fn new(ncpu: u32, kernel_release: &str) -> Self {
        Self {
            ncpu: ncpu.max(1),
            kernel_release: kernel_release.to_owned(),
            first: None,
            busy: 0,
            idle: 0,
            last: None,
            load: [0.0; 3],
        }
    }

    /// Folds in a sample and returns `(file name, contents)` for every fake file.
    pub fn update(&mut self, s: &Sample) -> Vec<(&'static str, String)> {
        let first = self.first.get_or_insert_with(|| s.clone()).clone();
        if let Some(last) = &self.last {
            let dt = (s.uptime - last.uptime).max(0.0);
            let wall = (dt * USER_HZ as f64 * f64::from(self.ncpu)) as u64;
            // A process that exited takes its ticks with it: never let the sum go backwards.
            let busy = s.busy_ticks.saturating_sub(last.busy_ticks).min(wall);
            self.busy += busy;
            self.idle += wall - busy;
            if dt > 0.0 {
                let running = busy as f64 / (dt * USER_HZ as f64);
                for (l, window) in self.load.iter_mut().zip([60.0, 300.0, 900.0]) {
                    let decay = (-dt / window).exp();
                    *l = *l * decay + running * (1.0 - decay);
                }
            }
        } else {
            // Before the first interval: what the app used before the session started is
            // "busy since boot"; the remainder of the CPUs' time since boot is idle.
            let wall = (s.uptime * USER_HZ as f64 * f64::from(self.ncpu)) as u64;
            self.busy = s.busy_ticks.min(wall);
            self.idle = wall - self.busy;
        }
        self.last = Some(s.clone());
        // Fixed at the first sample, as on a real system (boot time does not drift).
        let btime = first.now_unix.saturating_sub(first.uptime as u64);
        let idle_secs = self.idle as f64 / USER_HZ as f64;
        vec![
            (
                "stat",
                render_stat(self.ncpu, self.busy, self.idle, btime, s),
            ),
            ("loadavg", render_loadavg(self.load, s)),
            ("uptime", format!("{:.2} {:.2}\n", s.uptime, idle_secs)),
            ("version", render_version(&self.kernel_release)),
            ("vmstat", render_vmstat(s.mem_free_kb)),
        ]
    }
}

/// `/proc/stat`: busy time as user time, spread evenly over the CPUs.
pub fn render_stat(ncpu: u32, busy: u64, idle: u64, btime: u64, s: &Sample) -> String {
    let mut out = String::new();
    let line = |out: &mut String, name: &str, user: u64, idle: u64| {
        let _ = writeln!(out, "{name} {user} 0 0 {idle} 0 0 0 0 0 0");
    };
    line(&mut out, "cpu ", busy, idle);
    let n = u64::from(ncpu);
    for c in 0..n {
        // Distribute the remainders to the first CPUs so the lines sum to the total.
        let share = |t: u64| t / n + u64::from(c < t % n);
        line(&mut out, &format!("cpu{c}"), share(busy), share(idle));
    }
    let _ = write!(
        out,
        "intr 0\nctxt 0\nbtime {btime}\nprocesses {}\nprocs_running 1\nprocs_blocked 0\nsoftirq 0 0 0 0 0 0 0 0 0 0 0\n",
        s.last_pid
    );
    out
}

pub fn render_loadavg(load: [f64; 3], s: &Sample) -> String {
    format!(
        "{:.2} {:.2} {:.2} 1/{} {}\n",
        load[0],
        load[1],
        load[2],
        s.processes.max(1),
        s.last_pid
    )
}

pub fn render_version(release: &str) -> String {
    format!("Linux version {release} (burrow@android) (Android kernel) #1 SMP PREEMPT\n")
}

pub fn render_vmstat(mem_free_kb: Option<u64>) -> String {
    let pages = mem_free_kb.unwrap_or(0) / 4;
    let mut out = format!("nr_free_pages {pages}\n");
    for k in [
        "pgpgin",
        "pgpgout",
        "pswpin",
        "pswpout",
        "pgfault",
        "pgmajfault",
    ] {
        let _ = writeln!(out, "{k} 0");
    }
    out
}

/// Samples the app's processes from the real `/proc` (what Android lets an app see).
/// `uptime` comes from the caller: Android passes `SystemClock.elapsedRealtime`.
pub fn sample(proc_root: &Path, uptime: f64) -> Sample {
    let uid = std::fs::metadata(proc_root.join("self"))
        .map(|m| m.uid())
        .ok();
    let (mut busy, mut processes, mut last_pid) = (0, 0, 0);
    if let Ok(dir) = std::fs::read_dir(proc_root) {
        for e in dir.flatten() {
            let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else {
                continue;
            };
            if uid.is_some() && e.metadata().map(|m| m.uid()).ok() != uid {
                continue;
            }
            let Ok(stat) = std::fs::read_to_string(e.path().join("stat")) else {
                continue;
            };
            if let Some(t) = cpu_ticks(&stat) {
                busy += t;
                processes += 1;
                last_pid = last_pid.max(pid);
            }
        }
    }
    let mem_free_kb = std::fs::read_to_string(proc_root.join("meminfo"))
        .ok()
        .and_then(|m| {
            m.lines()
                .find_map(|l| l.strip_prefix("MemFree:"))
                .and_then(|v| v.split_whitespace().next()?.parse().ok())
        });
    Sample {
        uptime,
        now_unix: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
        busy_ticks: busy,
        processes,
        last_pid,
        mem_free_kb,
    }
}

/// `utime + stime` from a `/proc/<pid>/stat` line (fields 14 and 15; the name may hold spaces).
pub fn cpu_ticks(stat: &str) -> Option<u64> {
    let rest = &stat[stat.rfind(')')? + 1..];
    let mut f = rest.split_whitespace().skip(11);
    Some(f.next()?.parse::<u64>().ok()? + f.next()?.parse::<u64>().ok()?)
}

/// Writes the files atomically (rename), so a reader never sees half a file.
pub fn write_files(dir: &Path, files: &[(&'static str, String)]) -> io::Result<()> {
    for (name, contents) in files {
        let tmp = dir.join(format!(".{name}.tmp"));
        std::fs::write(&tmp, contents)?;
        std::fs::rename(&tmp, dir.join(name))?;
    }
    Ok(())
}

/// Refreshes the files in `dir` every `period` on a thread until dropped.
pub struct Refresher {
    stop: Option<mpsc::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Refresher {
    /// Writes the files once (so they exist before proot starts), then keeps them fresh.
    /// `uptime_now` is the seconds since boot at this call.
    pub fn start(
        dir: PathBuf,
        ncpu: u32,
        kernel_release: &str,
        uptime_now: f64,
        period: Duration,
    ) -> io::Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let mut fp = FakeProc::new(ncpu, kernel_release);
        let t0 = Instant::now();
        let proc_root = PathBuf::from("/proc");
        let uptime = move || uptime_now + t0.elapsed().as_secs_f64();
        write_files(&dir, &fp.update(&sample(&proc_root, uptime())))?;
        let (tx, rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("burrow-fake-proc".into())
            .spawn(move || {
                while let Err(mpsc::RecvTimeoutError::Timeout) = rx.recv_timeout(period) {
                    let _ = write_files(&dir, &fp.update(&sample(&proc_root, uptime())));
                }
            })?;
        Ok(Self {
            stop: Some(tx),
            thread: Some(thread),
        })
    }
}

impl Drop for Refresher {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The file names written, for checks.
pub fn file_names() -> [&'static str; 5] {
    FAKE_PROC_FILES
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(uptime: f64, busy: u64) -> Sample {
        Sample {
            uptime,
            now_unix: 1_800_000_000,
            busy_ticks: busy,
            processes: 30,
            last_pid: 4321,
            mem_free_kb: Some(4_000_000),
        }
    }

    fn parse_cpu(stat: &str, name: &str) -> (u64, u64) {
        let l = stat
            .lines()
            .find(|l| l.split_whitespace().next() == Some(name))
            .unwrap();
        let f: Vec<u64> = l
            .split_whitespace()
            .skip(1)
            .map(|x| x.parse().unwrap())
            .collect();
        assert_eq!(f.len(), 10, "{l}");
        (f[0], f[3])
    }

    #[test]
    fn stat_counters_grow_and_per_cpu_lines_sum_to_the_total() {
        let mut fp = FakeProc::new(8, "6.1.99-android");
        let a = fp.update(&s(1000.0, 5_000));
        let b = fp.update(&s(1002.0, 5_400)); // 4 CPU-seconds busy out of 16
        let stat = |f: &Vec<(&str, String)>| f.iter().find(|x| x.0 == "stat").unwrap().1.clone();
        let (u0, i0) = parse_cpu(&stat(&a), "cpu");
        let (u1, i1) = parse_cpu(&stat(&b), "cpu");
        assert_eq!(u1 - u0, 400);
        assert_eq!(i1 - i0, 1600 - 400);
        let (mut su, mut si) = (0, 0);
        for c in 0..8 {
            let (u, i) = parse_cpu(&stat(&b), &format!("cpu{c}"));
            su += u;
            si += i;
        }
        assert_eq!((su, si), (u1, i1));
        assert!(stat(&b).contains("btime 1799999000\n"));
    }

    #[test]
    fn exited_processes_never_make_counters_go_backwards() {
        let mut fp = FakeProc::new(4, "x");
        fp.update(&s(10.0, 900));
        let b = fp.update(&s(12.0, 300)); // ticks dropped: a busy process exited
        let (u, i) = parse_cpu(&b[0].1, "cpu");
        let c = fp.update(&s(14.0, 500));
        let (u2, i2) = parse_cpu(&c[0].1, "cpu");
        assert!(u2 >= u && i2 > i);
        assert_eq!((u2 - u) + (i2 - i), 800);
    }

    #[test]
    fn loadavg_follows_the_busy_fraction() {
        let mut fp = FakeProc::new(8, "x");
        let mut t = 100.0;
        let mut busy = 0;
        fp.update(&s(t, busy));
        let mut out = Vec::new();
        for _ in 0..300 {
            t += 2.0;
            busy += 400; // two CPUs fully busy
            out = fp.update(&s(t, busy));
        }
        let l: Vec<f64> = out[1]
            .1
            .split_whitespace()
            .take(3)
            .map(|x| x.parse().unwrap())
            .collect();
        assert!((l[0] - 2.0).abs() < 0.05, "{l:?}");
        assert!(l[0] >= l[1] && l[1] >= l[2] && l[2] > 0.9, "{l:?}");
        assert!(out[1].1.ends_with(" 1/30 4321\n"));
    }

    #[test]
    fn uptime_version_vmstat_formats() {
        let mut fp = FakeProc::new(2, "6.1.99-android16");
        let f = fp.update(&s(123.456, 0));
        let get = |n| f.iter().find(|x| x.0 == n).unwrap().1.as_str();
        assert!(get("uptime").starts_with("123.46 "));
        assert_eq!(
            get("version"),
            "Linux version 6.1.99-android16 (burrow@android) (Android kernel) #1 SMP PREEMPT\n"
        );
        assert!(get("vmstat").starts_with("nr_free_pages 1000000\npgpgin 0\n"));
        assert_eq!(f.iter().map(|x| x.0).collect::<Vec<_>>(), file_names());
    }

    #[test]
    fn cpu_ticks_handles_names_with_spaces_and_parens() {
        let line = "1234 (kwin (wayland) x) S 1 1234 1234 0 -1 4194560 100 0 0 0 250 70 0 0 20 0 12 0 99 0";
        assert_eq!(cpu_ticks(line), Some(320));
        assert_eq!(cpu_ticks("garbage"), None);
    }

    #[test]
    fn refresher_writes_the_files_and_sampling_sees_this_process() {
        let dir = tempfile::tempdir().unwrap();
        let r = Refresher::start(
            dir.path().join("fp"),
            4,
            "6.0",
            50.0,
            Duration::from_millis(20),
        )
        .unwrap();
        for f in file_names() {
            assert!(dir.path().join("fp").join(f).is_file(), "{f}");
        }
        thread::sleep(Duration::from_millis(60));
        drop(r);
        let s = sample(Path::new("/proc"), 1.0);
        assert!(s.processes >= 1 && s.last_pid > 0);
    }
}
