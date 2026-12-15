//! Desktop driver for burrow-runtime, used by `ci/proot-hello-sim.sh` to run the same
//! install and proot-launch code the app runs, without a device.
//!
//!   burrow-rt install ARCHIVE IMAGES_DIR VERSION   -> extraction statistics
//!   burrow-rt proot-cmd SPEC.json                  -> {"argv": [...], "env": {...}}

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
        _ => {
            Err("usage: burrow-rt install ARCHIVE IMAGES_DIR VERSION | proot-cmd SPEC.json".into())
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
