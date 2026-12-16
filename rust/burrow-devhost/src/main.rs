//! `burrow-devhost --socket PATH [--size WxH] [--scale F] [--refresh HZ] [--control PATH]
//! [--agent PATH]`
//!
//! Runs the Burrow compositor headless on desktop Linux. Clients connect with
//! `WAYLAND_DISPLAY=PATH`; tests drive it through the control socket (one command per
//! connection, see `Devhost::command`), e.g. `echo "screenshot /tmp/a.png" | socat - UNIX:ctl`.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use burrow_compositor::Config;
use burrow_devhost::Devhost;
use calloop::generic::Generic;
use calloop::timer::{TimeoutAction, Timer};
use calloop::{EventLoop, Interest, Mode, PostAction};

struct Args {
    socket: PathBuf,
    control: Option<PathBuf>,
    agent: Option<PathBuf>,
    size: (i32, i32),
    scale: f64,
    refresh_hz: u32,
}

fn usage() -> ! {
    eprintln!(
        "usage: burrow-devhost --socket PATH [--size WxH] [--scale F] [--refresh HZ] [--control PATH] [--agent PATH]"
    );
    std::process::exit(2)
}

fn parse_args() -> Args {
    let mut args = Args {
        socket: PathBuf::new(),
        control: None,
        agent: None,
        size: (1280, 800),
        scale: 1.0,
        refresh_hz: 60,
    };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut val = || it.next().unwrap_or_else(|| usage());
        match a.as_str() {
            "--socket" => args.socket = val().into(),
            "--control" => args.control = Some(val().into()),
            "--agent" => args.agent = Some(val().into()),
            "--size" => {
                let v = val();
                let (w, h) = v.split_once('x').unwrap_or_else(|| usage());
                args.size = (
                    w.parse().unwrap_or_else(|_| usage()),
                    h.parse().unwrap_or_else(|_| usage()),
                );
            }
            "--scale" => args.scale = val().parse().unwrap_or_else(|_| usage()),
            "--refresh" => args.refresh_hz = val().parse().unwrap_or_else(|_| usage()),
            // Accepted for SPEC §10.2 compatibility; headless is the only mode so far.
            "--headless" => {}
            _ => usage(),
        }
    }
    if args.socket.as_os_str().is_empty() {
        usage();
    }
    args
}

fn serve_control(stream: UnixStream, devhost: &mut Devhost) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line)?;
    let reply = devhost.command(line.trim());
    (&stream).write_all(format!("{reply}\n").as_bytes())
}

fn main() -> std::io::Result<()> {
    let args = parse_args();
    let mut config = Config::new(&args.socket, args.size);
    config.scale = args.scale;
    config.refresh_mhz = (args.refresh_hz * 1000) as i32;
    let mut devhost = Devhost::new(&config)?;
    if let Some(path) = &args.agent {
        devhost.agent = Some(burrow_proto::host::AgentLink::listen(
            path,
            env!("CARGO_PKG_VERSION"),
            |msg, _| eprintln!("burrow-devhost: agent: {msg:?}"),
        )?);
    }

    let mut event_loop: EventLoop<Devhost> = EventLoop::try_new().map_err(std::io::Error::other)?;
    let handle = event_loop.handle();
    let fds: Vec<_> = devhost
        .compositor
        .poll_fds()
        .iter()
        .map(|fd| fd.try_clone_to_owned())
        .collect::<Result<_, _>>()?;
    for fd in fds {
        handle
            .insert_source(Generic::new(fd, Interest::READ, Mode::Level), |_, _, d| {
                if let Err(e) = d.compositor.dispatch() {
                    eprintln!("burrow-devhost: dispatch: {e}");
                }
                Ok(PostAction::Continue)
            })
            .map_err(|e| std::io::Error::other(e.to_string()))?;
    }

    let period = Duration::from_nanos(1_000_000_000 / u64::from(args.refresh_hz.max(1)));
    // Absolute deadlines, so the simulated vsync does not drift by the work per frame.
    let mut next = Instant::now() + period;
    handle
        .insert_source(Timer::from_deadline(next), move |_, _, d| {
            d.vsync();
            next += period;
            let now = Instant::now();
            if next < now {
                next = now + period; // skipped frames
            }
            TimeoutAction::ToInstant(next)
        })
        .map_err(|e| std::io::Error::other(e.to_string()))?;

    if let Some(path) = &args.control {
        let _ = std::fs::remove_file(path);
        let listener = UnixListener::bind(path)?;
        listener.set_nonblocking(true)?;
        handle
            .insert_source(
                Generic::new(listener, Interest::READ, Mode::Level),
                |_, listener, d| {
                    while let Ok((stream, _)) = listener.accept() {
                        if let Err(e) = serve_control(stream, d) {
                            eprintln!("burrow-devhost: control: {e}");
                        }
                    }
                    Ok(PostAction::Continue)
                },
            )
            .map_err(|e| std::io::Error::other(e.to_string()))?;
    }

    eprintln!(
        "burrow-devhost: WAYLAND_DISPLAY={} size={}x{} scale={}",
        args.socket.display(),
        args.size.0,
        args.size.1,
        args.scale
    );
    let signal = event_loop.get_signal();
    event_loop
        .run(None, &mut devhost, |d| {
            if d.quit {
                signal.stop();
            }
        })
        .map_err(std::io::Error::other)?;
    if let Some(path) = &args.control {
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}
