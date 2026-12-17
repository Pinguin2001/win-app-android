//! Desktop driver for burrow-runtime, used by `ci/proot-hello-sim.sh` to run the same
//! install and proot-launch code the app runs, without a device.
//!
//!   burrow-rt install ARCHIVE IMAGES_DIR VERSION   -> extraction statistics
//!   burrow-rt proot-cmd SPEC.json                  -> {"argv": [...], "env": {...}}
//!   burrow-rt fake-proc DIR [SECONDS]              -> writes the fake /proc files (once, or
//!                                                     every 2 s for SECONDS)
//!   burrow-rt freeze|thaw|count PID                -> stops / continues / counts the processes
//!                                                     under PID (a hidden session, SPEC §6.13)

use burrow_runtime::{image, proot::ProotSpec};
use std::path::Path;
use std::process::exit;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["install", archive, images, version] => {
            image::install_rootfs(Path::new(archive), Path::new(images), version, |_| {})
                .map(|(rootfs, s)| format!("{} {s:?}", rootfs.display()))
                .map_err(|e| e.to_string())
        }
        ["proot-cmd", spec] => std::fs::read_to_string(spec)
            .map_err(|e| e.to_string())
            .and_then(|j| serde_json::from_str::<ProotSpec>(&j).map_err(|e| e.to_string()))
            .and_then(|s| s.build().map_err(|e| e.to_string()))
            .and_then(|c| serde_json::to_string(&c).map_err(|e| e.to_string())),
        ["fake-proc", dir, rest @ ..] => fake_proc(dir, rest.first().copied()),
        [verb @ ("freeze" | "thaw" | "count"), pid] => {
            use burrow_runtime::freeze;
            let proc_root = Path::new("/proc");
            pid.parse::<i32>()
                .map_err(|e| e.to_string())
                .and_then(|pid| match *verb {
                    "freeze" => freeze::freeze(proc_root, pid).map_err(|e| e.to_string()),
                    "thaw" => freeze::thaw(proc_root, pid).map_err(|e| e.to_string()),
                    _ => Ok(freeze::descendants(proc_root, pid).len()),
                })
                .map(|n| n.to_string())
        }
        _ => {
            Err("usage: burrow-rt install ARCHIVE IMAGES_DIR VERSION | proot-cmd SPEC.json | fake-proc DIR [SECONDS] | freeze|thaw|count PID".into())
        }
    };
    match result {
        Ok(out) => println!("{out}"),
        Err(e) => {
            eprintln!("burrow-rt: {e}");
            exit(1);
        }
    }
}

fn fake_proc(dir: &str, seconds: Option<&str>) -> Result<String, String> {
    use burrow_runtime::fakeproc::Refresher;
    use std::time::Duration;
    let uptime = std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|u| u.split_whitespace().next()?.parse().ok())
        .unwrap_or(0.0);
    let release = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let ncpu = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
    let r = Refresher::start(
        dir.into(),
        ncpu,
        release.trim(),
        uptime,
        Duration::from_secs(2),
    )
    .map_err(|e| e.to_string())?;
    if let Some(s) = seconds {
        std::thread::sleep(Duration::from_secs(s.parse().map_err(|_| "bad SECONDS")?));
    }
    drop(r);
    Ok(format!("wrote {dir}"))
}
