//! `burrow-bench` guest side (SPEC §6.3.2): latency of the syscalls proot translates.
//!
//! Runs inside the guest (under proot, or natively for a baseline) and prints one JSON line
//! per operation: `{"op":"stat","n":20000,"p50_us":..,"p99_us":..}`. The host harness that
//! runs it on both devices and adds the Plasma cold-start phases lands with M3/M7; this is
//! the scaffold every proot or loader change already reports numbers with.
//!
//! Usage: `burrow-bench [--iterations N] [--path FILE] [--link SYMLINK] [--exec PROGRAM]`
//!
//! `burrow-bench ahb …` measures the presenter's damage copy instead (see [`ahb`]); that one
//! runs on the host (the Android build, `libburrow_bench.so`), not in the guest.

mod ahb;
#[path = "../../burrow-android/src/pixels.rs"]
mod pixels;
mod share;

use std::fs::{self, File};
use std::process::{Command, Stdio};
use std::time::Instant;

struct Args {
    iterations: usize,
    path: String,
    link: String,
    exec: String,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        iterations: 20_000,
        path: "/usr/lib/os-release".into(),
        link: "/etc/os-release".into(),
        exec: "/bin/true".into(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--iterations" => {
                a.iterations = value()?.parse().map_err(|e| format!("--iterations: {e}"))?
            }
            "--path" => a.path = value()?,
            "--link" => a.link = value()?,
            "--exec" => a.exec = value()?,
            "-h" | "--help" => {
                return Err("usage: burrow-bench [--iterations N] [--path FILE] [--link SYMLINK] [--exec PROGRAM]".into());
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if a.iterations == 0 {
        return Err("--iterations must be > 0".into());
    }
    Ok(a)
}

/// Percentile of sorted samples (nearest rank).
fn percentile(sorted: &[f64], p: f64) -> f64 {
    let rank = ((p / 100.0) * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

fn measure(op: &str, n: usize, mut f: impl FnMut() -> std::io::Result<()>) -> Result<(), String> {
    // Warm up caches (proot's, the kernel's) so the numbers reflect steady state.
    for _ in 0..n.min(100) {
        f().map_err(|e| format!("{op}: {e}"))?;
    }
    let mut samples = Vec::with_capacity(n);
    for _ in 0..n {
        let t = Instant::now();
        f().map_err(|e| format!("{op}: {e}"))?;
        samples.push(t.elapsed().as_secs_f64() * 1e6);
    }
    samples.sort_by(f64::total_cmp);
    let line = serde_json::json!({
        "op": op,
        "n": n,
        "p50_us": (percentile(&samples, 50.0) * 10.0).round() / 10.0,
        "p99_us": (percentile(&samples, 99.0) * 10.0).round() / 10.0,
    });
    println!("{line}");
    Ok(())
}

/// The CPUs this process may run on (`Cpus_allowed_list`), so a pinned run shows its placement.
fn report_affinity() {
    let allowed = fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("Cpus_allowed_list:"))
                .map(|v| v.trim().to_owned())
        })
        .unwrap_or_else(|| "?".into());
    println!(
        "{}",
        serde_json::json!({ "op": "affinity", "cpus_allowed": allowed })
    );
}

fn run(a: &Args) -> Result<(), String> {
    report_affinity();
    measure("stat", a.iterations, || fs::metadata(&a.path).map(drop))?;
    measure("open_close", a.iterations, || File::open(&a.path).map(drop))?;
    measure("readlink", a.iterations, || {
        fs::read_link(&a.link).map(drop)
    })?;
    // exec is ~100x slower than a path syscall: fewer rounds keep the run short.
    measure("exec", (a.iterations / 100).max(20), || {
        let status = Command::new(&a.exec)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::other(format!(
                "{} exited with {status}",
                a.exec
            )))
        }
    })
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("ahb-share") {
        match share::parse(std::env::args().skip(2)).and_then(|a| share::run(&a)) {
            Ok(true) => return,
            Ok(false) => std::process::exit(1),
            Err(e) => {
                eprintln!("burrow-bench ahb-share: {e}");
                std::process::exit(2);
            }
        }
    }
    if std::env::args().nth(1).as_deref() == Some("ahb") {
        if let Err(e) = ahb::parse(std::env::args().skip(2)).and_then(|a| ahb::run(&a)) {
            eprintln!("burrow-bench ahb: {e}");
            std::process::exit(2);
        }
        return;
    }
    let result = parse_args().and_then(|a| run(&a));
    if let Err(e) = result {
        eprintln!("burrow-bench: {e}");
        std::process::exit(2);
    }
}

#[cfg(test)]
mod tests {
    use super::percentile;

    #[test]
    fn nearest_rank_percentiles() {
        let s: Vec<f64> = (1..=100).map(f64::from).collect();
        assert_eq!(percentile(&s, 50.0), 50.0);
        assert_eq!(percentile(&s, 99.0), 99.0);
        assert_eq!(percentile(&[7.0], 99.0), 7.0);
    }
}
