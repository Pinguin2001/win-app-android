//! Desktop host for `burrow-compositor` (SPEC §10.2): runs the compositor headless, keeps a
//! composited framebuffer for screenshots and takes commands (input, resize, screenshot) on a
//! control socket, so protocol and client tests run without a phone.

pub mod png;
pub mod presenter;

use std::io;
use std::path::Path;

use burrow_compositor::{Compositor, Config, Cursor, ScrollSource};
pub use presenter::HeadlessPresenter;

/// The compositor plus the headless presenter.
pub struct Devhost {
    pub compositor: Compositor,
    pub presenter: HeadlessPresenter,
    pub quit: bool,
    /// The pointer's look as of the last `cursor` command.
    pub cursor: Cursor,
    /// The guest agent's control socket (`--agent PATH`, SPEC §6.9).
    pub agent: Option<burrow_proto::host::AgentLink>,
}

impl Devhost {
    pub fn new(config: &Config) -> io::Result<Self> {
        Ok(Self {
            compositor: Compositor::new(config)?,
            presenter: HeadlessPresenter::default(),
            quit: false,
            cursor: Cursor::Named("default"),
            agent: None,
        })
    }

    /// One vsync: render if anything changed, then release frame callbacks.
    pub fn vsync(&mut self) {
        if self.compositor.needs_frame() {
            self.compositor.render(&mut self.presenter);
            // Headless: the frame is "on screen" as soon as it is rendered.
            if let Some(frame) = self.compositor.frame_done(None) {
                self.compositor
                    .presented(frame, self.compositor.now(), false);
            }
        }
    }

    /// Writes the current framebuffer as PNG.
    pub fn screenshot(&mut self, path: &Path) -> io::Result<()> {
        // Include commits that arrived since the last vsync.
        self.vsync();
        let (w, h, rgba) = self.presenter.framebuffer();
        if w == 0 || h == 0 {
            return Err(io::Error::other("nothing rendered yet"));
        }
        std::fs::write(path, png::encode_rgba(w, h, rgba))
    }

    /// Runs one control command and returns the reply line.
    ///
    /// Commands (positions in physical pixels):
    /// `screenshot PATH`, `motion X Y`, `button CODE 0|1`, `axis DX DY`, `key EVDEV 0|1`,
    /// `touch-down ID X Y`, `touch-motion ID X Y`, `touch-up ID`, `touch-frame`,
    /// `resize W H [SCALE]`, `layout XKB-LAYOUT [VARIANT]`, `cursor`, `layers`, `stats`, `quit`,
    /// `agent` (the guest session's state: `connected=… ready_ms=… exited=…`),
    /// `agent-stop` (asks the session to log out).
    pub fn command(&mut self, line: &str) -> String {
        match self.try_command(line) {
            Ok(reply) => reply,
            Err(e) => format!("error {e}"),
        }
    }

    fn try_command(&mut self, line: &str) -> Result<String, String> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let num = |i: usize| -> Result<f64, String> {
            words
                .get(i)
                .ok_or_else(|| format!("missing argument {i}"))?
                .parse::<f64>()
                .map_err(|e| e.to_string())
        };
        let t = self.compositor.now_ms();
        let c = &mut self.compositor;
        match words.first().copied().unwrap_or("") {
            "screenshot" => {
                let path = words.get(1).ok_or("missing path")?;
                self.screenshot(Path::new(path))
                    .map_err(|e| e.to_string())?;
            }
            "motion" => c.pointer_motion(num(1)?, num(2)?, t),
            "button" => c.pointer_button(num(1)? as u32, num(2)? != 0.0, t),
            "axis" => c.pointer_axis(num(1)?, num(2)?, None, ScrollSource::Continuous, t),
            "key" => c.key(num(1)? as u32, num(2)? != 0.0, t),
            "touch-down" => c.touch_down(num(1)? as u32, num(2)?, num(3)?, t),
            "touch-motion" => c.touch_motion(num(1)? as u32, num(2)?, num(3)?, t),
            "touch-up" => c.touch_up(num(1)? as u32, t),
            "touch-frame" => c.touch_frame(),
            "resize" => {
                let scale = if words.len() > 3 { num(3)? } else { 1.0 };
                c.set_output((num(1)? as i32, num(2)? as i32), scale, 60_000);
            }
            "agent" => {
                let s = self.agent.as_ref().ok_or("no --agent socket")?.state();
                let opt = |v: Option<String>| v.unwrap_or_else(|| "-".into());
                return Ok(format!(
                    "ok connected={} version={} refused={} ready_ms={} exited={}",
                    s.connected,
                    opt(s.agent_version),
                    s.refused,
                    opt(s.ready_ms.map(|v| v.to_string())),
                    opt(s.exited.map(|v| v.to_string())),
                ));
            }
            "agent-stop" => {
                self.agent
                    .as_ref()
                    .ok_or("no --agent socket")?
                    .request(burrow_proto::Msg::RequestStop)
                    .map_err(|e| e.to_string())?;
            }
            "layers" => {
                self.vsync();
                let layers: Vec<String> = self
                    .presenter
                    .last_frame
                    .iter()
                    .map(|l| {
                        format!(
                            "{}:{}x{}+{}+{}",
                            l.id, l.dst.size.w, l.dst.size.h, l.dst.loc.x, l.dst.loc.y
                        )
                    })
                    .collect();
                return Ok(format!("ok {}", layers.join(" ")));
            }
            "layout" => {
                let layout = words.get(1).ok_or("missing layout")?;
                c.set_keyboard_layout(layout, words.get(2).copied().unwrap_or(""))?;
            }
            "cursor" => {
                if let Some(cursor) = c.take_cursor() {
                    self.cursor = cursor;
                }
                return Ok(match &self.cursor {
                    Cursor::Hidden => "ok hidden".into(),
                    Cursor::Named(name) => format!("ok named {name}"),
                    Cursor::Image(i) => format!(
                        "ok image {}x{} size={}x{} hotspot={},{}",
                        i.width, i.height, i.size.0, i.size.1, i.hotspot.0, i.hotspot.1
                    ),
                });
            }
            "stats" => {
                let s = c.stats();
                return Ok(format!(
                    "ok toplevels={} frames={} layer_updates={} damaged_px={} copied_px={}",
                    c.toplevel_count(),
                    s.frames,
                    s.layer_updates,
                    s.damaged_px,
                    self.presenter.stats.copied_px
                ));
            }
            "quit" => self.quit = true,
            other => return Err(format!("unknown command {other:?}")),
        }
        Ok("ok".into())
    }
}
