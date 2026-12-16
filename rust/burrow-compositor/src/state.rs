//! Protocol state and Smithay handler implementations (Appendix A globals).

use std::time::Instant;

use smithay::backend::renderer::utils::{RendererSurfaceStateUserData, on_commit_buffer_handler};
use smithay::delegate_compositor;
use smithay::delegate_data_device;
use smithay::delegate_fractional_scale;
use smithay::delegate_output;
use smithay::delegate_pointer_constraints;
use smithay::delegate_presentation;
use smithay::delegate_relative_pointer;
use smithay::delegate_seat;
use smithay::delegate_shm;
use smithay::delegate_single_pixel_buffer;
use smithay::delegate_viewporter;
use smithay::delegate_xdg_shell;
use smithay::input::pointer::CursorImageStatus;
use smithay::input::{Seat, SeatHandler, SeatState};
use smithay::output::Output;
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel;
use smithay::reexports::wayland_server::backend::{ClientData, ClientId, DisconnectReason};
use smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer;
use smithay::reexports::wayland_server::protocol::wl_seat::WlSeat;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::{Client, Resource};
use smithay::utils::{Logical, Physical, SERIAL_COUNTER, Serial, Size, Transform};
use smithay::wayland::buffer::BufferHandler;
use smithay::wayland::compositor::{
    CompositorClientState, CompositorHandler, CompositorState, send_surface_state, with_states,
};
use smithay::wayland::fractional_scale::{
    FractionalScaleHandler, FractionalScaleManagerState, with_fractional_scale,
};
use smithay::wayland::output::{OutputHandler, OutputManagerState};
use smithay::wayland::pointer_constraints::{
    PointerConstraintsHandler, PointerConstraintsState, with_pointer_constraint,
};
use smithay::wayland::presentation::{PresentationFeedbackCallback, PresentationState};
use smithay::wayland::relative_pointer::RelativePointerManagerState;
use smithay::wayland::selection::SelectionHandler;
use smithay::wayland::selection::data_device::{
    ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
};
use smithay::wayland::shell::xdg::{
    PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
};
use smithay::wayland::shm::{ShmHandler, ShmState};
use smithay::wayland::single_pixel_buffer::SinglePixelBufferState;
use smithay::wayland::viewporter::ViewporterState;

/// Everything the protocol handlers mutate. Owned by [`crate::Compositor`].
pub struct State {
    pub(crate) compositor_state: CompositorState,
    pub(crate) xdg_shell_state: XdgShellState,
    pub(crate) shm_state: ShmState,
    pub(crate) seat_state: SeatState<State>,
    pub(crate) data_device_state: DataDeviceState,
    #[allow(dead_code)] // keeps the globals alive
    pub(crate) output_manager_state: OutputManagerState,
    #[allow(dead_code)]
    pub(crate) viewporter_state: ViewporterState,
    #[allow(dead_code)]
    pub(crate) fractional_scale_state: FractionalScaleManagerState,
    #[allow(dead_code)]
    pub(crate) presentation_state: PresentationState,
    /// `wp_single_pixel_buffer_manager_v1`: KWin's nested output is a 1×1 black buffer
    /// stretched by a viewport, with its layers as subsurfaces (KWin ≥ 6.7 requires it).
    #[allow(dead_code)]
    pub(crate) single_pixel_state: SinglePixelBufferState,
    /// `zwp_pointer_constraints_v1` + `zwp_relative_pointer_manager_v1` (required by KWin's
    /// nested backend; pointer capture proper is M4).
    #[allow(dead_code)]
    pub(crate) pointer_constraints_state: PointerConstraintsState,
    #[allow(dead_code)]
    pub(crate) relative_pointer_state: RelativePointerManagerState,
    pub(crate) seat: Seat<State>,
    pub(crate) output: Output,
    /// Toplevels in stacking order (first = bottom). The primary client (KWin) has one.
    pub(crate) toplevels: Vec<ToplevelSurface>,
    /// Popups with their parent and position relative to it (logical).
    pub(crate) popups: Vec<PopupSurface>,
    /// Output size in logical units (physical / scale): what toplevels are configured to.
    pub(crate) logical_size: Size<i32, Logical>,
    /// Output size in physical pixels.
    pub(crate) physical_size: Size<i32, Physical>,
    pub(crate) scale: f64,
    pub(crate) started: Instant,
    /// Something changed since the last frame: a commit, a new or removed surface, a resize.
    pub(crate) dirty: bool,
    /// The presenter declined a layer's content in the last frame (see `Presenter::layer`).
    pub(crate) retry: bool,
    /// Newest toplevel, to get the keyboard once it maps (focus before the first configure
    /// crashes some clients, e.g. foot 1.16).
    pub(crate) focus_on_map: Option<WlSurface>,
    /// Presentation feedback of the commits in the last rendered frame.
    pub(crate) pending_feedback: Vec<PresentationFeedbackCallback>,
    /// What the client under the pointer asked the pointer to look like.
    pub(crate) cursor: CursorImageStatus,
    /// The cursor (or its surface's content, or the scale) changed since the host last took it.
    pub(crate) cursor_dirty: bool,
    /// Key repeat delay (ms) and rate (keys/s) for keyboards created later.
    pub(crate) repeat: (i32, i32),
}

impl State {
    /// Milliseconds since start, for input events and frame callbacks.
    pub(crate) fn now_ms(&self) -> u32 {
        self.started.elapsed().as_millis() as u32
    }

    /// Applies a new output size and scale, and reconfigures every surface for it.
    pub(crate) fn set_output(&mut self, physical: Size<i32, Physical>, scale: f64) {
        self.physical_size = physical;
        self.cursor_dirty |= self.scale != scale;
        self.scale = scale;
        // Truncate, so logical × scale never exceeds the physical size (§6.6 Scale).
        self.logical_size = (
            ((physical.w as f64 / scale) as i32).max(1),
            ((physical.h as f64 / scale) as i32).max(1),
        )
            .into();
        for toplevel in self.toplevels.clone() {
            with_states(toplevel.wl_surface(), |states| {
                with_fractional_scale(states, |fs| fs.set_preferred_scale(scale));
            });
            if toplevel.is_initial_configure_sent() {
                self.configure_fullscreen(&toplevel);
            }
        }
    }

    /// Configures a toplevel as the fullscreen window filling the output (§6.6 window model).
    pub(crate) fn configure_fullscreen(&self, toplevel: &ToplevelSurface) {
        let size = self.logical_size;
        let output = self.output.clone();
        toplevel.with_pending_state(|s| {
            s.states.set(xdg_toplevel::State::Fullscreen);
            s.states.set(xdg_toplevel::State::Activated);
            s.size = Some(size);
            s.fullscreen_output = toplevel
                .wl_surface()
                .client()
                .and_then(|c| output.client_outputs(&c).next());
        });
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        } else {
            toplevel.send_configure();
        }
    }
}

/// Whether the surface has a buffer attached (is shown).
fn is_mapped(surface: &WlSurface) -> bool {
    with_states(surface, |states| {
        states
            .data_map
            .get::<RendererSurfaceStateUserData>()
            .is_some_and(|d| d.lock().unwrap().buffer().is_some())
    })
}

/// Per-client data: Smithay's compositor state lives here so it is dropped with the client.
#[derive(Default)]
pub(crate) struct ClientState {
    pub(crate) compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

impl CompositorHandler for State {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor_state
    }

    fn new_surface(&mut self, surface: &WlSurface) {
        // Every surface learns the preferred fractional scale (§6.6 Scale) and enters the output.
        let scale = self.scale;
        with_states(surface, |states| {
            with_fractional_scale(states, |fs| fs.set_preferred_scale(scale));
            // wl_compositor v6: integer buffer scale stays 1, no buffer transform.
            send_surface_state(surface, states, 1, Transform::Normal);
        });
        self.output.enter(surface);
    }

    fn commit(&mut self, surface: &WlSurface) {
        // Tracks buffer, damage, viewport and scale per surface (RendererSurfaceState).
        on_commit_buffer_handler::<Self>(surface);
        self.dirty = true;
        if matches!(&self.cursor, CursorImageStatus::Surface(s) if s == surface) {
            self.cursor_dirty = true;
        }
        if self.focus_on_map.as_ref() == Some(surface) && is_mapped(surface) {
            self.focus_on_map = None;
            if let Some(kbd) = self.seat.get_keyboard() {
                kbd.set_focus(self, Some(surface.clone()), SERIAL_COUNTER.next_serial());
            }
        }
        // xdg-shell needs an initial configure in reply to the first commit.
        if let Some(t) = self.toplevels.iter().find(|t| t.wl_surface() == surface)
            && !t.is_initial_configure_sent()
        {
            self.configure_fullscreen(&t.clone());
        }
        if let Some(p) = self.popups.iter().find(|p| p.wl_surface() == surface)
            && !p.is_initial_configure_sent()
        {
            let _ = p.send_configure();
        }
    }
}

impl BufferHandler for State {
    fn buffer_destroyed(&mut self, _buffer: &WlBuffer) {}
}

impl ShmHandler for State {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl XdgShellHandler for State {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        // The newest toplevel goes on top and gets the keyboard once mapped.
        self.focus_on_map = Some(surface.wl_surface().clone());
        self.toplevels.push(surface);
        self.dirty = true;
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.toplevels.retain(|t| t != &surface);
        self.dirty = true;
        if self.focus_on_map.as_ref() == Some(surface.wl_surface()) {
            self.focus_on_map = None;
        }
        let next = self.toplevels.last().map(|t| t.wl_surface().clone());
        let serial = SERIAL_COUNTER.next_serial();
        if let Some(kbd) = self.seat.get_keyboard() {
            kbd.set_focus(self, next, serial);
        }
    }

    fn new_popup(&mut self, surface: PopupSurface, positioner: PositionerState) {
        // Place where the client asked; the output is large enough for KWin's menus.
        surface.with_pending_state(|s| s.geometry = positioner.get_geometry());
        self.popups.push(surface);
    }

    fn popup_destroyed(&mut self, surface: PopupSurface) {
        self.popups.retain(|p| p != &surface);
        self.dirty = true;
    }

    fn grab(&mut self, _surface: PopupSurface, _seat: WlSeat, _serial: Serial) {}

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|s| s.geometry = positioner.get_geometry());
        surface.send_repositioned(token);
    }
}

impl SeatHandler for State {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seat_state
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        self.cursor = image;
        self.cursor_dirty = true;
        // A cursor surface needs frame callbacks like any other.
        self.dirty = true;
    }
}

impl SelectionHandler for State {
    type SelectionUserData = ();
}

impl DataDeviceHandler for State {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device_state
    }
}
impl ClientDndGrabHandler for State {}
impl ServerDndGrabHandler for State {}

impl OutputHandler for State {}

impl FractionalScaleHandler for State {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        let scale = self.scale;
        with_states(&surface, |states| {
            with_fractional_scale(states, |fs| fs.set_preferred_scale(scale));
        });
    }
}

delegate_compositor!(State);
delegate_shm!(State);
delegate_xdg_shell!(State);
delegate_seat!(State);
delegate_data_device!(State);
delegate_output!(State);
delegate_viewporter!(State);
delegate_fractional_scale!(State);
delegate_presentation!(State);
delegate_single_pixel_buffer!(State);
delegate_pointer_constraints!(State);
delegate_relative_pointer!(State);

impl PointerConstraintsHandler for State {
    /// A lock or confinement takes effect at once if the pointer is on that surface (the
    /// usual case: a client asks while it has the pointer); otherwise on the next motion.
    fn new_constraint(
        &mut self,
        surface: &WlSurface,
        pointer: &smithay::input::pointer::PointerHandle<Self>,
    ) {
        if pointer.current_focus().as_ref() == Some(surface) {
            with_pointer_constraint(surface, pointer, |c| {
                if let Some(c) = c {
                    c.activate();
                }
            });
        }
    }

    fn cursor_position_hint(
        &mut self,
        _surface: &WlSurface,
        _pointer: &smithay::input::pointer::PointerHandle<Self>,
        _location: smithay::utils::Point<f64, smithay::utils::Logical>,
    ) {
    }
}
