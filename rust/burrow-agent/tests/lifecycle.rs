//! The agent against a fake host: Hello, SessionReady when the bus name appears (a fake
//! `dbus-send` on PATH), Ping/Pong, SessionExited with the child's code.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::process::Command;
use std::time::Duration;

use burrow_proto::{Envelope, Kind, Msg};

#[test]
fn reports_ready_and_exit_code() {
    let dir = std::env::temp_dir().join(format!("burrow-agent-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // plasmashell "registers" once the marker file exists.
    let marker = dir.join("ready");
    let fake = dir.join("dbus-send");
    fs::write(
        &fake,
        format!(
            "#!/bin/sh\ncase \"$*\" in *NameHasOwner*) [ -e {} ] && echo '   boolean true' || echo '   boolean false';; esac\n",
            marker.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let sock = dir.join("control.sock");
    let listener = UnixListener::bind(&sock).unwrap();

    let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
    let mut agent = Command::new(env!("CARGO_BIN_EXE_burrow-agent"))
        .args([
            "--",
            "sh",
            "-c",
            &format!("sleep 0.3; touch {}; sleep 0.8; exit 3", marker.display()),
        ])
        .env("BURROW_CONTROL", &sock)
        .env("PATH", path)
        .spawn()
        .unwrap();

    let (mut conn, _) = listener.accept().unwrap();
    conn.set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut writer = conn.try_clone().unwrap();
    let mut next = || Envelope::read_from(&mut conn).unwrap().expect("message");

    let first = next();
    assert!(
        matches!(first.msg, Msg::Hello { proto_major: 1, .. }),
        "{first:?}"
    );
    Envelope {
        id: 99,
        kind: Kind::Request,
        msg: Msg::Ping,
    }
    .write_to(&mut writer)
    .unwrap();

    let mut got = Vec::new();
    loop {
        let e = next();
        let end = matches!(e.msg, Msg::SessionExited { .. });
        got.push(e);
        if end {
            break;
        }
    }
    assert!(
        got.iter()
            .any(|e| e.id == 99 && e.kind == Kind::Response && e.msg == Msg::Pong),
        "{got:?}"
    );
    let ready = got
        .iter()
        .find_map(|e| match e.msg {
            Msg::SessionReady { startup_ms } => Some(startup_ms),
            _ => None,
        })
        .expect("SessionReady");
    assert!((250..1500).contains(&ready), "ready after {ready} ms");
    assert_eq!(got.last().unwrap().msg, Msg::SessionExited { code: 3 });
    assert_eq!(agent.wait().unwrap().code(), Some(3));
    let _ = fs::remove_dir_all(&dir);
}
