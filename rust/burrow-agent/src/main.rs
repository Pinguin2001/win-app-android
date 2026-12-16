//! `burrow-agent`: the guest side of the control protocol (SPEC §6.9).
//!
//! Started by `session-start` inside the session's D-Bus (`dbus-run-session -- burrow-agent
//! -- startplasma-wayland`). It connects to the host at `$BURROW_CONTROL`, says `Hello`,
//! starts the session command as its child and reports:
//! - `SessionReady` once `org.kde.plasmashell` owns its name on the session bus (the panel is
//!   up), with the time since the agent started;
//! - `SessionExited` with the child's exit code when it ends; the agent then exits with it.
//!
//! It answers `Ping` and handles `RequestStop` (Plasma logout over D-Bus; SIGTERM to the
//! session if that fails). Without `$BURROW_CONTROL` it only runs the session.
//!
//! D-Bus is reached through `dbus-send` (in every image, part of `dbus`): a few calls during
//! startup and at stop, so no D-Bus library is linked.

use std::io;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use burrow_proto::{Envelope, Kind, Msg, PROTO_MAJOR, hello};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// How often the bus is asked whether plasmashell is up.
const READY_POLL: Duration = Duration::from_millis(250);
/// The bus name whose owner means "the desktop is up".
const READY_NAME: &str = "org.kde.plasmashell";

fn log(msg: &str) {
    eprintln!("burrow-agent: {msg}");
}

/// The connection to the host; all writes go through one lock.
#[derive(Clone)]
struct Host {
    stream: Option<Arc<Mutex<UnixStream>>>,
    next_id: Arc<AtomicU64>,
}

impl Host {
    fn connect(path: Option<String>) -> Self {
        let stream = path.and_then(|p| {
            // The host listens before it starts proot; a few retries cover a slow accept.
            for _ in 0..50 {
                match UnixStream::connect(&p) {
                    Ok(s) => return Some(Arc::new(Mutex::new(s))),
                    Err(_) => thread::sleep(Duration::from_millis(100)),
                }
            }
            log(&format!("cannot connect to {p}; running without the host"));
            None
        });
        Self {
            stream,
            next_id: Arc::new(AtomicU64::new(1)),
        }
    }

    fn send(&self, kind: Kind, id: Option<u64>, msg: Msg) {
        let Some(s) = &self.stream else { return };
        let id = id.unwrap_or_else(|| self.next_id.fetch_add(1, Ordering::Relaxed));
        let env = Envelope { id, kind, msg };
        if let Ok(mut s) = s.lock()
            && let Err(e) = env.write_to(&mut *s)
        {
            log(&format!("send: {e}"));
        }
    }

    fn reader(&self) -> Option<UnixStream> {
        self.stream.as_ref()?.lock().ok()?.try_clone().ok()
    }
}

/// Whether `name` has an owner on the session bus.
fn bus_has_owner(name: &str) -> bool {
    Command::new("dbus-send")
        .args([
            "--session",
            "--print-reply=literal",
            "--dest=org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus.NameHasOwner",
            &format!("string:{name}"),
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("true"))
}

/// Asks Plasma to log out; `false` if the call failed (no session manager yet).
fn logout() -> bool {
    Command::new("dbus-send")
        .args([
            "--session",
            "--print-reply",
            "--dest=org.kde.Shutdown",
            "/Shutdown",
            "org.kde.Shutdown.logout",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn terminate(pid: u32) {
    let _ = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status();
}

/// Handles requests from the host until it hangs up.
fn serve(host: Host, mut stream: UnixStream, child_pid: u32) {
    loop {
        let env = match Envelope::read_from(&mut stream) {
            Ok(Some(e)) => e,
            Ok(None) => {
                log("host closed the control socket");
                return;
            }
            Err(e) => {
                log(&format!("control socket: {e}"));
                return;
            }
        };
        match env.msg {
            Msg::Hello {
                proto_major,
                version,
                ..
            } => {
                log(&format!("host {version}, protocol {proto_major}"));
                if proto_major != PROTO_MAJOR {
                    log("protocol major mismatch: the host will refuse this image");
                }
            }
            Msg::Ping => host.send(Kind::Response, Some(env.id), Msg::Pong),
            Msg::RequestStop => {
                log("stop requested");
                if !logout() {
                    log("logout over D-Bus failed; terminating the session");
                    terminate(child_pid);
                }
                host.send(Kind::Response, Some(env.id), Msg::Pong);
            }
            Msg::OutputInfo {
                width,
                height,
                scale,
                refresh_mhz,
            } => log(&format!(
                "output {width}x{height} scale {scale} {:.1} Hz",
                refresh_mhz as f64 / 1000.0
            )),
            other => log(&format!("ignored {other:?}")),
        }
    }
}

fn spawn(cmd: &[String]) -> io::Result<Child> {
    Command::new(&cmd[0]).args(&cmd[1..]).spawn()
}

fn exit_code(status: ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
}

fn main() {
    let start = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd: Vec<String> = match args.first().map(String::as_str) {
        Some("--") => args[1..].to_vec(),
        Some("-h" | "--help") | None => {
            eprintln!("usage: burrow-agent [--] SESSION_COMMAND [ARGS...]");
            std::process::exit(2);
        }
        _ => args,
    };
    if cmd.is_empty() {
        eprintln!("usage: burrow-agent [--] SESSION_COMMAND [ARGS...]");
        std::process::exit(2);
    }

    let host = Host::connect(std::env::var("BURROW_CONTROL").ok());
    host.send(Kind::Event, None, hello(VERSION, &[]));

    let mut child = match spawn(&cmd) {
        Ok(c) => c,
        Err(e) => {
            log(&format!("cannot start {}: {e}", cmd[0]));
            host.send(Kind::Event, None, Msg::SessionExited { code: 127 });
            std::process::exit(127);
        }
    };
    let pid = child.id();
    log(&format!("session {} started (pid {pid})", cmd.join(" ")));

    if let Some(stream) = host.reader() {
        let h = host.clone();
        thread::spawn(move || serve(h, stream, pid));
    }

    let done = Arc::new(AtomicBool::new(false));
    {
        let host = host.clone();
        let done = Arc::clone(&done);
        thread::spawn(move || {
            while !done.load(Ordering::Relaxed) {
                if bus_has_owner(READY_NAME) {
                    let ms = start.elapsed().as_millis() as u64;
                    log(&format!("session ready after {ms} ms"));
                    host.send(Kind::Event, None, Msg::SessionReady { startup_ms: ms });
                    return;
                }
                thread::sleep(READY_POLL);
            }
        });
    }

    let code = match child.wait() {
        Ok(s) => exit_code(s),
        Err(e) => {
            log(&format!("wait: {e}"));
            1
        }
    };
    done.store(true, Ordering::Relaxed);
    log(&format!("session exited with {code}"));
    host.send(Kind::Event, None, Msg::SessionExited { code });
    std::process::exit(code);
}
