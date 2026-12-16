//! Burrow's host Wayland compositor (SPEC §6.6).
//!
//! A minimal compositor for one primary client (KWin, nested), which still behaves correctly
//! with any well-behaved client (`foot`, `weston-simple-*`). It is platform-agnostic: the host
//! (Android in `burrow-android`, desktop in `burrow-devhost`) owns the event loop and the
//! [`Presenter`], and drives [`Compositor`] through a few calls:
//!
//! 1. Poll [`Compositor::poll_fds`]; on readiness call [`Compositor::dispatch`].
//! 2. When [`Compositor::needs_frame`] is true, wait for the next vsync, then call
//!    [`Compositor::render`] with the presenter and [`Compositor::frame_done`] right after it
//!    (or at vsync when nothing changed). When the frame is on screen, report its real present
//!    time with [`Compositor::presented`] (or [`Compositor::discarded`]).
//! 3. Feed input through the `pointer_*`, `key` and `touch_*` methods (physical pixels).

mod cursor;
mod input;
mod scene;
mod shm;
mod state;

use std::collections::BTreeMap;
use std::io;
use std::os::fd::{AsFd, BorrowedFd};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use smithay::input::SeatState;
use smithay::input::keyboard::XkbConfig;
use smithay::input::pointer::CursorImageStatus;
use smithay::output::{Mode, Output, PhysicalProperties, Scale, Subpixel};
use smithay::reexports::wayland_server::protocol::wl_shm;
use smithay::reexports::wayland_server::{Display, ListeningSocket};
use smithay::utils::{Clock, Monotonic, Transform};
use smithay::wayland::compositor::CompositorState;
use smithay::wayland::fractional_scale::FractionalScaleManagerState;
use smithay::wayland::output::OutputManagerState;
use smithay::wayland::pointer_constraints::PointerConstraintsState;
use smithay::wayland::presentation::{PresentationFeedbackCallback, PresentationState};
use smithay::wayland::relative_pointer::RelativePointerManagerState;
use smithay::wayland::selection::data_device::DataDeviceState;
use smithay::wayland::shell::xdg::XdgShellState;
use smithay::wayland::shm::ShmState;
use smithay::wayland::single_pixel_buffer::SinglePixelBufferState;
use smithay::wayland::viewporter::ViewporterState;

pub use cursor::{Cursor, CursorImage, MAX_CURSOR_SIZE};
pub use input::ScrollSource;
pub use scene::{Layer, LayerId, Presenter, ShmContent};
pub use smithay::reexports::wayland_server::protocol::wl_shm::Format as ShmFormat;
pub use smithay::utils::{Buffer as BufferCoords, Logical, Physical, Point, Rectangle, Size};
pub use state::State;

/// `CLOCK_MONOTONIC`, the clock of presentation timestamps and frame callback times.
const CLOCK_MONOTONIC: u32 = 1;

/// Output and seat parameters chosen by the host.
#[derive(Clone, Debug)]
pub struct Config {
    /// Absolute path of the listening socket (an app-private directory on Android).
    pub socket: PathBuf,
    /// Output size in physical pixels (the `SurfaceView` size).
    pub size: (i32, i32),
    /// Fractional scale advertised through `wp_fractional_scale_v1` (`wl_output.scale` stays 1).
    pub scale: f64,
    /// Display refresh rate in millihertz.
    pub refresh_mhz: i32,
    /// XKB layout name (RMLVO layout), e.g. `us` or `de`.
    pub xkb_layout: String,
    /// XKB variant, may be empty.
    pub xkb_variant: String,
    /// Key repeat delay (ms) and rate (keys/s), from the system settings.
    pub repeat: (i32, i32),
}

impl Config {
    /// A config with defaults for everything but the socket and size.
    pub fn new(socket: impl Into<PathBuf>, size: (i32, i32)) -> Self {
        Self {
            socket: socket.into(),
            size,
            scale: 1.0,
            refresh_mhz: 60_000,
            xkb_layout: "us".into(),
            xkb_variant: String::new(),
            repeat: (600, 25),
        }
    }
}

/// Counters for the perf HUD and tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Frames handed to the presenter.
    pub frames: u64,
    /// Layers passed with new content, over all frames.
    pub layer_updates: u64,
    /// Damaged pixels passed to the presenter, over all frames.
    pub damaged_px: u64,
}

/// The compositor: Wayland display, listening socket and protocol state.
pub struct Compositor {
    display: Display<State>,
    listener: ListeningSocket,
    socket: PathBuf,
    state: State,
    clock: Clock<Monotonic>,
    refresh: Duration,
    seq: u64,
    /// Presentation feedback of submitted frames, waiting for their present time.
    awaiting: BTreeMap<u64, Vec<PresentationFeedbackCallback>>,
    stats: Stats,
}

/// A submitted frame whose `wp_presentation_feedback` waits for [`Compositor::presented`] or
/// [`Compositor::discarded`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FrameId(u64);

/// Frames whose feedback may wait at once; an older one is discarded beyond this (a host that
/// lost track of a frame must not leak its feedback).
const MAX_AWAITING: usize = 8;

impl Compositor {
    /// Binds the socket and creates the globals of SPEC Appendix A.
    pub fn new(config: &Config) -> io::Result<Self> {
        let display = Display::<State>::new().map_err(io::Error::other)?;
        let dh = display.handle();
        // A stale socket from a crashed run would make bind fail.
        if config.socket.exists() {
            std::fs::remove_file(&config.socket)?;
        }
        let listener = ListeningSocket::bind_absolute(config.socket.clone())
            .map_err(|e| io::Error::other(format!("bind {}: {e}", config.socket.display())))?;

        // wl_compositor v6 (Appendix A), plus wl_subcompositor.
        let compositor_state = CompositorState::new_v6::<State>(&dh);
        let xdg_shell_state = XdgShellState::new::<State>(&dh);
        // ABGR first: the patched KWin readback writes it without a swizzle (§6.6 Buffers).
        let shm_state =
            ShmState::new::<State>(&dh, [wl_shm::Format::Abgr8888, wl_shm::Format::Xbgr8888]);
        let mut seat_state = SeatState::new();
        let data_device_state = DataDeviceState::new::<State>(&dh);
        let output_manager_state = OutputManagerState::new_with_xdg_output::<State>(&dh);
        let viewporter_state = ViewporterState::new::<State>(&dh);
        let fractional_scale_state = FractionalScaleManagerState::new::<State>(&dh);
        let presentation_state = PresentationState::new::<State>(&dh, CLOCK_MONOTONIC);
        let single_pixel_state = SinglePixelBufferState::new::<State>(&dh);
        let pointer_constraints_state = PointerConstraintsState::new::<State>(&dh);
        let relative_pointer_state = RelativePointerManagerState::new::<State>(&dh);

        let output = Output::new(
            "burrow-0".into(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "Burrow".into(),
                model: "Android".into(),
            },
        );
        output.create_global::<State>(&dh);

        let mut seat = seat_state.new_wl_seat(&dh, "seat0");
        let xkb = XkbConfig {
            layout: &config.xkb_layout,
            variant: &config.xkb_variant,
            ..XkbConfig::default()
        };
        if let Err(e) = seat.add_keyboard(xkb, config.repeat.0, config.repeat.1) {
            // Without XKB data there is no keyboard; pointer and touch still work.
            eprintln!("burrow-compositor: no keyboard: {e:?}");
        }
        seat.add_pointer();
        seat.add_touch();

        let state = State {
            compositor_state,
            xdg_shell_state,
            shm_state,
            seat_state,
            data_device_state,
            output_manager_state,
            viewporter_state,
            fractional_scale_state,
            presentation_state,
            single_pixel_state,
            pointer_constraints_state,
            relative_pointer_state,
            seat,
            output,
            toplevels: Vec::new(),
            popups: Vec::new(),
            logical_size: (1, 1).into(),
            physical_size: (1, 1).into(),
            scale: 1.0,
            started: Instant::now(),
            dirty: true,
            retry: false,
            focus_on_map: None,
            pending_feedback: Vec::new(),
            cursor: CursorImageStatus::default_named(),
            cursor_dirty: true,
            repeat: config.repeat,
        };
        let mut compositor = Self {
            display,
            listener,
            socket: config.socket.clone(),
            state,
            clock: Clock::new(),
            refresh: Duration::from_secs(1),
            seq: 0,
            awaiting: BTreeMap::new(),
            stats: Stats::default(),
        };
        compositor.set_output(config.size, config.scale, config.refresh_mhz);
        Ok(compositor)
    }

    /// The socket path clients connect to (`WAYLAND_DISPLAY` may be this absolute path).
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// File descriptors to poll for readability: the listener and the client connections.
    pub fn poll_fds(&mut self) -> [BorrowedFd<'_>; 2] {
        [self.listener.as_fd(), self.display.backend().poll_fd()]
    }

    /// Accepts new clients, dispatches client requests and flushes replies. Never blocks.
    pub fn dispatch(&mut self) -> io::Result<()> {
        while let Some(stream) = self.listener.accept()? {
            self.display
                .handle()
                .insert_client(stream, Arc::new(state::ClientState::default()))?;
        }
        self.display.dispatch_clients(&mut self.state)?;
        self.display.flush_clients()?;
        Ok(())
    }

    /// Flushes pending events to clients (after input or frame callbacks).
    pub fn flush(&mut self) -> io::Result<()> {
        self.display.flush_clients()
    }

    /// Resizes or rescales the output (rotation, freeform resize, DeX). Physical pixels.
    pub fn set_output(&mut self, size: (i32, i32), scale: f64, refresh_mhz: i32) {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let physical: Size<i32, Physical> = (size.0.max(1), size.1.max(1)).into();
        let mode = Mode {
            size: physical,
            refresh: refresh_mhz,
        };
        self.state.output.change_current_state(
            Some(mode),
            Some(Transform::Normal),
            Some(Scale::Custom {
                advertised_integer: 1,
                fractional: scale,
            }),
            Some((0, 0).into()),
        );
        self.state.output.set_preferred(mode);
        self.refresh = Duration::from_nanos(1_000_000_000_000 / refresh_mhz.max(1000) as u64);
        self.state.set_output(physical, scale);
        self.state.dirty = true;
    }

    /// Asks for a frame although nothing changed (the presenter got a new display surface and
    /// must put its layers there again).
    pub fn request_frame(&mut self) {
        self.state.dirty = true;
    }

    /// Whether the host should schedule a vsync: content changed or clients wait for a frame.
    pub fn needs_frame(&self) -> bool {
        self.state.dirty
    }

    /// Hands every visible layer to `presenter`, bottom to top, with the shm content of the
    /// layers that changed and their damage in buffer pixels. Returns whether a frame was
    /// submitted.
    pub fn render<P: Presenter + ?Sized>(&mut self, presenter: &mut P) -> bool {
        let presented = scene::render(&mut self.state, presenter, &mut self.stats);
        if presented {
            self.stats.frames += 1;
        }
        presented
    }

    /// The frame was submitted for the vsync at `time` (monotonic; `None` = now): sends
    /// `wl_surface.frame` callbacks and flushes. Returns the frame's id when it carries
    /// presentation feedback, which waits for [`Self::presented`] or [`Self::discarded`].
    pub fn frame_done(&mut self, time: Option<Duration>) -> Option<FrameId> {
        let now: Duration = self.clock.now().into();
        let time = time.unwrap_or(now);
        self.seq += 1;
        scene::frame_callbacks(&mut self.state, time);
        cursor::frame_done(&self.state.cursor, time.as_millis() as u32);
        // A layer the presenter could not take yet needs another frame.
        self.state.dirty = std::mem::take(&mut self.state.retry);
        let feedback = std::mem::take(&mut self.state.pending_feedback);
        let id = (!feedback.is_empty()).then(|| {
            self.awaiting.insert(self.seq, feedback);
            FrameId(self.seq)
        });
        while self.awaiting.len() > MAX_AWAITING {
            if let Some((_, old)) = self.awaiting.pop_first() {
                scene::discard_feedback(old);
            }
        }
        let _ = self.display.flush_clients();
        id
    }

    /// `frame` went on screen at `time` (monotonic): sends `wp_presentation_feedback.presented`.
    /// `hw_clock` says the time comes from the display hardware (a present fence).
    pub fn presented(&mut self, frame: FrameId, time: Duration, hw_clock: bool) {
        if let Some(fb) = self.awaiting.remove(&frame.0) {
            scene::present_feedback(&self.state, fb, time, self.refresh, frame.0, hw_clock);
            let _ = self.display.flush_clients();
        }
    }

    /// `frame` never reached the screen: sends `wp_presentation_feedback.discarded`.
    pub fn discarded(&mut self, frame: FrameId) {
        if let Some(fb) = self.awaiting.remove(&frame.0) {
            scene::discard_feedback(fb);
            let _ = self.display.flush_clients();
        }
    }

    /// The pointer's new look, if it changed since the last call: a client set another cursor,
    /// redrew its cursor surface, or the scale changed.
    pub fn take_cursor(&mut self) -> Option<Cursor> {
        if !std::mem::take(&mut self.state.cursor_dirty) {
            return None;
        }
        Some(cursor::resolve(&self.state.cursor, self.state.scale))
    }

    /// Where the pointer is, in physical pixels.
    pub fn pointer_location(&self) -> (f64, f64) {
        let p = self
            .state
            .seat
            .get_pointer()
            .map(|p| p.current_location())
            .unwrap_or_default();
        (p.x * self.state.scale, p.y * self.state.scale)
    }

    /// Switches the keyboard to another XKB layout (`de`, `us`, …) and variant; clients get
    /// the new keymap. Creates the keyboard if XKB data was missing at start.
    pub fn set_keyboard_layout(&mut self, layout: &str, variant: &str) -> Result<(), String> {
        let xkb = XkbConfig {
            layout,
            variant,
            ..XkbConfig::default()
        };
        match self.state.seat.get_keyboard() {
            Some(kbd) => kbd
                .set_xkb_config(&mut self.state, xkb)
                .map_err(|e| format!("keymap {layout}({variant}): {e:?}")),
            None => {
                let (delay, rate) = self.state.repeat;
                self.state
                    .seat
                    .add_keyboard(xkb, delay, rate)
                    .map(|_| ())
                    .map_err(|e| format!("keyboard {layout}({variant}): {e:?}"))
            }
        }?;
        let _ = self.flush();
        Ok(())
    }

    /// Whether the seat has a keyboard (XKB data was found).
    pub fn has_keyboard(&self) -> bool {
        self.state.seat.get_keyboard().is_some()
    }

    /// Counters since start.
    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Number of mapped toplevels (tests and the HUD).
    pub fn toplevel_count(&self) -> usize {
        self.state.toplevels.len()
    }

    /// Output scale (physical pixels per logical pixel).
    pub fn scale(&self) -> f64 {
        self.state.scale
    }

    /// Current output size in logical units (what toplevels are configured to).
    pub fn logical_size(&self) -> (i32, i32) {
        (self.state.logical_size.w, self.state.logical_size.h)
    }

    /// Milliseconds on the input clock (for hosts that do not carry event times).
    pub fn now_ms(&self) -> u32 {
        self.state.now_ms()
    }

    /// Now on `CLOCK_MONOTONIC`, the clock of presentation timestamps.
    pub fn now(&self) -> Duration {
        self.clock.now().into()
    }
}

impl Drop for Compositor {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket);
    }
}
