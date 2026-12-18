//! The control protocol between the host app and `burrow-agent` in the guest (SPEC §6.9).
//!
//! Transport: a stream socket (proot: the Unix socket `$BURROW_CONTROL`, which the host
//! listens on; AVF: vsock port 5000). Framing: a u32 little-endian length, then one
//! postcard-encoded [`Envelope`]. The first message each side sends is [`Msg::Hello`]; on a
//! major-version mismatch the host refuses and asks for an image update.
//!
//! **Compatibility rule:** postcard encodes enum variants by index, so variants and fields are
//! only ever appended, never reordered or removed. A breaking change bumps [`PROTO_MAJOR`].

pub mod host;
pub mod hwbuffer;

use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};

/// Bumped on any incompatible change; the host refuses an agent with another major.
pub const PROTO_MAJOR: u16 = 1;
/// Bumped when messages are appended (compatible).
pub const PROTO_MINOR: u16 = 0;
/// Upper bound for one frame (clipboard images included); larger frames are refused.
pub const MAX_FRAME: u32 = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Request,
    Response,
    Event,
}

/// One message on the wire. `id` pairs a response with its request; events use a fresh id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    pub id: u64,
    pub kind: Kind,
    pub msg: Msg,
}

/// Messages (v1). Append only (see the module docs).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Msg {
    /// First message from each side.
    Hello {
        proto_major: u16,
        proto_minor: u16,
        /// The sender's version (agent or app), for logs.
        version: String,
        /// Optional features the sender supports, e.g. `"clipboard"`.
        capabilities: Vec<String>,
    },
    Ping,
    Pong,
    /// guest → host: `plasmashell` registered on the session bus: the desktop is up.
    SessionReady {
        /// Milliseconds from the agent's start to this point.
        startup_ms: u64,
    },
    /// host → guest: log out cleanly (`org.kde.Shutdown.logout`).
    RequestStop,
    /// guest → host: the session process exited with this code (the agent exits next).
    SessionExited {
        code: i32,
    },
    /// host → guest: the output's mode; the agent applies what the nested configure cannot.
    OutputInfo {
        width: u32,
        height: u32,
        scale: f64,
        refresh_mhz: u32,
    },
    /// Either way: a request failed; `text` says why.
    Error {
        text: String,
    },
}

impl Envelope {
    pub fn event(id: u64, msg: Msg) -> Self {
        Self {
            id,
            kind: Kind::Event,
            msg,
        }
    }

    /// Encodes the frame: length prefix and body.
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        let body = postcard::to_stdvec(self).map_err(io::Error::other)?;
        let len = u32::try_from(body.len())
            .ok()
            .filter(|&l| l <= MAX_FRAME)
            .ok_or_else(|| io::Error::other("frame too large"))?;
        let mut out = Vec::with_capacity(4 + body.len());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&body);
        Ok(out)
    }

    /// Writes one frame (a single `write_all`, so frames from one writer never interleave).
    pub fn write_to(&self, w: &mut impl Write) -> io::Result<()> {
        w.write_all(&self.encode()?)?;
        w.flush()
    }

    /// Reads one frame. `Ok(None)` at a clean end of stream (between frames).
    pub fn read_from(r: &mut impl Read) -> io::Result<Option<Self>> {
        let mut len = [0u8; 4];
        match r.read_exact(&mut len) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e),
        }
        let len = u32::from_le_bytes(len);
        if len > MAX_FRAME {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("frame of {len} bytes exceeds the limit"),
            ));
        }
        let mut body = vec![0u8; len as usize];
        r.read_exact(&mut body)?;
        postcard::from_bytes(&body)
            .map(Some)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
}

/// The `Hello` this side sends.
pub fn hello(version: &str, capabilities: &[&str]) -> Msg {
    Msg::Hello {
        proto_major: PROTO_MAJOR,
        proto_minor: PROTO_MINOR,
        version: version.to_owned(),
        capabilities: capabilities.iter().map(|c| (*c).to_owned()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip_and_end_cleanly() {
        let msgs = [
            Envelope::event(1, hello("0.1.0", &["clipboard"])),
            Envelope::event(2, Msg::SessionReady { startup_ms: 4200 }),
            Envelope {
                id: 3,
                kind: Kind::Request,
                msg: Msg::OutputInfo {
                    width: 2800,
                    height: 1752,
                    scale: 1.708,
                    refresh_mhz: 120_000,
                },
            },
        ];
        let mut wire = Vec::new();
        for m in &msgs {
            m.write_to(&mut wire).unwrap();
        }
        let mut r = &wire[..];
        for m in &msgs {
            assert_eq!(Envelope::read_from(&mut r).unwrap().as_ref(), Some(m));
        }
        assert_eq!(Envelope::read_from(&mut r).unwrap(), None);
    }

    /// The wire format is a contract with images already installed: this pins it.
    #[test]
    fn golden_session_ready() {
        let bytes = Envelope::event(7, Msg::SessionReady { startup_ms: 300 })
            .encode()
            .unwrap();
        // len=5 | id 7 | kind Event (2) | variant 3 | varint 300 (0xac 0x02)
        assert_eq!(bytes, [5, 0, 0, 0, 7, 2, 3, 0xac, 0x02]);
    }

    #[test]
    fn oversized_and_truncated_frames_are_errors() {
        let mut big = &(MAX_FRAME + 1).to_le_bytes()[..];
        assert!(Envelope::read_from(&mut big).is_err());
        let mut cut = &[9u8, 0, 0, 0, 1][..];
        assert!(Envelope::read_from(&mut cut).is_err());
    }
}
