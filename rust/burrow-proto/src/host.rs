//! The host end of the control socket (proot: a Unix socket the host listens on before it
//! starts the guest). Shared by the Android app and `burrow-devhost`.

use std::io;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use crate::{Envelope, Kind, Msg, PROTO_MAJOR, hello};

/// What the host knows about the guest session.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentState {
    /// An agent is connected now.
    pub connected: bool,
    /// The agent's version from its `Hello`.
    pub agent_version: Option<String>,
    /// The agent speaks another protocol major: refused ("update the image").
    pub refused: bool,
    /// `SessionReady`: milliseconds from agent start to plasmashell on the bus.
    pub ready_ms: Option<u64>,
    /// `SessionExited` code.
    pub exited: Option<i32>,
}

/// Listens for the agent; one connection at a time (a restarted session reconnects).
pub struct AgentLink {
    state: Arc<Mutex<AgentState>>,
    writer: Arc<Mutex<Option<UnixStream>>>,
    next_id: Arc<AtomicU64>,
}

impl AgentLink {
    /// Binds `path` (removing a stale socket) and serves agents on a thread. `on_msg` sees
    /// every message the agent sends, after the state was updated.
    pub fn listen(
        path: &Path,
        version: &str,
        on_msg: impl Fn(&Msg, &AgentState) + Send + 'static,
    ) -> io::Result<Self> {
        let _ = std::fs::remove_file(path);
        let listener = UnixListener::bind(path)?;
        let link = Self {
            state: Arc::default(),
            writer: Arc::default(),
            next_id: Arc::new(AtomicU64::new(1)),
        };
        let (state, writer, next_id) = (
            Arc::clone(&link.state),
            Arc::clone(&link.writer),
            Arc::clone(&link.next_id),
        );
        let version = version.to_owned();
        thread::Builder::new()
            .name("burrow-agent-link".into())
            .spawn(move || {
                for conn in listener.incoming() {
                    let Ok(mut conn) = conn else { continue };
                    if let Ok(mut s) = state.lock() {
                        *s = AgentState {
                            connected: true,
                            ..AgentState::default()
                        };
                    }
                    if let Ok(mut w) = writer.lock() {
                        let id = next_id.fetch_add(1, Ordering::Relaxed);
                        let _ = Envelope::event(id, hello(&version, &[])).write_to(&mut conn);
                        *w = conn.try_clone().ok();
                    }
                    serve(&mut conn, &state, &on_msg);
                    if let Ok(mut s) = state.lock() {
                        s.connected = false;
                    }
                    if let Ok(mut w) = writer.lock() {
                        *w = None;
                    }
                }
            })?;
        Ok(link)
    }

    pub fn state(&self) -> AgentState {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Sends a request to the agent; an error if none is connected.
    pub fn request(&self, msg: Msg) -> io::Result<()> {
        let mut w = self
            .writer
            .lock()
            .map_err(|_| io::Error::other("poisoned"))?;
        let conn = w
            .as_mut()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "no agent"))?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        Envelope {
            id,
            kind: Kind::Request,
            msg,
        }
        .write_to(conn)
    }
}

fn serve(conn: &mut UnixStream, state: &Mutex<AgentState>, on_msg: &impl Fn(&Msg, &AgentState)) {
    while let Ok(Some(env)) = Envelope::read_from(conn) {
        let Ok(mut s) = state.lock() else { return };
        match &env.msg {
            Msg::Hello {
                proto_major,
                version,
                ..
            } => {
                s.agent_version = Some(version.clone());
                s.refused = *proto_major != PROTO_MAJOR;
            }
            Msg::SessionReady { startup_ms } => s.ready_ms = Some(*startup_ms),
            Msg::SessionExited { code } => s.exited = Some(*code),
            _ => {}
        }
        let snapshot = s.clone();
        drop(s);
        on_msg(&env.msg, &snapshot);
        if snapshot.refused {
            return;
        }
    }
}
