//! Headless screenshot tests with real clients (SPEC §10.2, M2 acceptance on devhost):
//! `burrow-devhost` runs as a process, clients connect to it, and the test drives input and
//! takes screenshots through the control socket. A test is skipped (passes with a note) when
//! its client is not installed; CI installs them (`.github/workflows/rust.yml`).

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Devhost {
    child: Child,
    dir: PathBuf,
}

impl Devhost {
    fn start(name: &str, size: &str, scale: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("burrow-devhost-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_burrow-devhost"))
            .args(["--headless", "--size", size, "--scale", scale])
            .arg("--socket")
            .arg(dir.join("wayland"))
            .arg("--control")
            .arg(dir.join("ctl"))
            .stderr(Stdio::null())
            .spawn()
            .expect("start burrow-devhost");
        let host = Self { child, dir };
        host.wait_for(|| host.dir.join("ctl").exists(), "control socket");
        host
    }

    fn wait_for(&self, mut cond: impl FnMut() -> bool, what: &str) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !cond() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn ctl(&self, cmd: &str) -> String {
        let mut s = UnixStream::connect(self.dir.join("ctl")).unwrap();
        s.write_all(format!("{cmd}\n").as_bytes()).unwrap();
        let mut reply = String::new();
        BufReader::new(&s).read_line(&mut reply).unwrap();
        let reply = reply.trim().to_string();
        assert!(reply.starts_with("ok"), "{cmd}: {reply}");
        reply
    }

    fn stat(&self, key: &str) -> u64 {
        let reply = self.ctl("stats");
        reply
            .split_whitespace()
            .find_map(|kv| kv.strip_prefix(&format!("{key}=")))
            .unwrap_or_else(|| panic!("{key} not in {reply}"))
            .parse()
            .unwrap()
    }

    fn layers(&self) -> Vec<String> {
        self.ctl("layers")
            .split_whitespace()
            .skip(1)
            .map(str::to_string)
            .collect()
    }

    /// Takes a screenshot and returns (width, height, RGBA) decoded from our stored-deflate PNG.
    fn screenshot(&self, name: &str) -> (usize, usize, Vec<u8>) {
        let path = self.dir.join(name);
        self.ctl(&format!("screenshot {}", path.display()));
        decode_png(&std::fs::read(path).unwrap())
    }

    fn client(&self, program: &str, args: &[&str]) -> Child {
        Command::new(program)
            .args(args)
            .env("WAYLAND_DISPLAY", self.dir.join("wayland"))
            .env("XDG_RUNTIME_DIR", &self.dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap_or_else(|e| panic!("start {program}: {e}"))
    }
}

impl Drop for Devhost {
    fn drop(&mut self) {
        let _ = UnixStream::connect(self.dir.join("ctl")).and_then(|mut s| s.write_all(b"quit\n"));
        if self.child.wait_timeout_ms(2000).is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

trait WaitTimeout {
    fn wait_timeout_ms(&mut self, ms: u64) -> Option<std::process::ExitStatus>;
}

impl WaitTimeout for Child {
    fn wait_timeout_ms(&mut self, ms: u64) -> Option<std::process::ExitStatus> {
        let deadline = Instant::now() + Duration::from_millis(ms);
        loop {
            if let Ok(Some(status)) = self.try_wait() {
                return Some(status);
            }
            if Instant::now() > deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

struct Kill(Child);
impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn have(program: &str) -> bool {
    let found = std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()));
    if !found {
        eprintln!("SKIPPED: {program} is not installed");
    }
    found
}

/// Decodes the PNGs written by `burrow_devhost::png` (stored deflate, filter 0, RGBA).
fn decode_png(png: &[u8]) -> (usize, usize, Vec<u8>) {
    let width = u32::from_be_bytes(png[16..20].try_into().unwrap()) as usize;
    let height = u32::from_be_bytes(png[20..24].try_into().unwrap()) as usize;
    let mut pos = 8;
    let mut z = Vec::new();
    while pos < png.len() {
        let len = u32::from_be_bytes(png[pos..pos + 4].try_into().unwrap()) as usize;
        if &png[pos + 4..pos + 8] == b"IDAT" {
            z.extend_from_slice(&png[pos + 8..pos + 8 + len]);
        }
        pos += 12 + len;
    }
    let mut raw = Vec::new();
    let mut p = 2;
    loop {
        let last = z[p] & 1;
        let n = u16::from_le_bytes([z[p + 1], z[p + 2]]) as usize;
        raw.extend_from_slice(&z[p + 5..p + 5 + n]);
        p += 5 + n;
        if last == 1 {
            break;
        }
    }
    let rgba = raw
        .chunks_exact(width * 4 + 1)
        .flat_map(|row| row[1..].to_vec())
        .collect();
    (width, height, rgba)
}

fn distinct_colours(rgba: &[u8]) -> usize {
    let mut seen = std::collections::HashSet::new();
    for px in rgba.chunks_exact(4).step_by(7) {
        seen.insert([px[0], px[1], px[2]]);
    }
    seen.len()
}

#[test]
fn weston_simple_shm_renders_and_animates() {
    if !have("weston-simple-shm") {
        return;
    }
    let host = Devhost::start("shm", "1280x800", "1");
    let _client = Kill(host.client("weston-simple-shm", &[]));
    host.wait_for(|| host.stat("frames") >= 30, "30 frames");
    assert_eq!(host.layers().len(), 1);
    let (w, h, rgba) = host.screenshot("a.png");
    assert_eq!((w, h), (1280, 800));
    assert!(
        distinct_colours(&rgba) > 50,
        "weston-simple-shm draws a colourful pattern"
    );
    // It animates: a later frame differs.
    std::thread::sleep(Duration::from_millis(200));
    let (_, _, later) = host.screenshot("b.png");
    assert_ne!(rgba, later);
}

#[test]
fn weston_subsurfaces_gives_one_layer_per_surface() {
    if !have("weston-subsurfaces") {
        return;
    }
    let host = Devhost::start("sub", "1280x800", "1");
    let _client = Kill(host.client("weston-subsurfaces", &[]));
    host.wait_for(|| host.layers().len() >= 3, "three layers");
    let layers = host.layers();
    assert_eq!(layers.len(), 3, "{layers:?}");
}

#[test]
fn foot_takes_keyboard_input_and_relayouts_on_rotation() {
    if !have("foot") {
        return;
    }
    let host = Devhost::start("foot", "1280x800", "1.5");
    let out = host.dir.join("typed");
    let script = format!("read x; printf %s \"$x\" > {}; sleep 30", out.display());
    let _client = Kill(host.client("foot", &["sh", "-c", &script]));
    host.wait_for(
        || host.stat("toplevels") == 1 && host.stat("layer_updates") > 0,
        "foot",
    );
    // Type "abc" + Enter (evdev KEY_A 30, KEY_B 48, KEY_C 46, KEY_ENTER 28).
    for key in [30, 48, 46, 28] {
        host.ctl(&format!("key {key} 1"));
        host.ctl(&format!("key {key} 0"));
    }
    host.wait_for(
        || out.exists() && !std::fs::read(&out).unwrap().is_empty(),
        "typed text",
    );
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "abc");

    let (_, _, rgba) = host.screenshot("landscape.png");
    assert!(distinct_colours(&rgba) > 2, "text is drawn");

    // Rotate: foot must resize its buffer to the new output (800×1280 at 1.5).
    host.ctl("resize 800 1280 1.5");
    host.wait_for(
        || {
            host.layers()
                .first()
                .is_some_and(|l| l.contains(":800x1280+") || l.contains(":799x1279+"))
        },
        "foot relayout",
    );
    let (w, h, _) = host.screenshot("portrait.png");
    assert_eq!((w, h), (800, 1280));
}
