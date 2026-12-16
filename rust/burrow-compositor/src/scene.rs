//! Scene: walks the surface trees and hands each mapped surface to the [`Presenter`] as a layer.
//!
//! Every surface with a buffer is its own layer (§6.6: KWin's output, its overlay subsurfaces
//! and its cursor each map to one child `ASurfaceControl`). Nothing is composited here.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use smithay::backend::renderer::utils::{CommitCounter, RendererSurfaceStateUserData};
use smithay::reexports::wayland_protocols::wp::presentation_time::server::wp_presentation_feedback;
use smithay::reexports::wayland_server::protocol::wl_shm;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Buffer as BufferCoords, Logical, Physical, Point, Rectangle, Size};
use smithay::wayland::compositor::{
    SurfaceAttributes, SurfaceData, TraversalAction, get_parent, with_states,
    with_surface_tree_downward, with_surface_tree_upward,
};
use smithay::wayland::presentation::{
    PresentationFeedbackCachedState, PresentationFeedbackCallback, Refresh,
};
use smithay::wayland::shell::xdg::SurfaceCachedState;
use smithay::wayland::single_pixel_buffer::get_single_pixel_buffer;

use crate::Stats;
use crate::shm;
use crate::state::State;

/// Stable identity of a layer: one per `wl_surface`, for the surface's lifetime.
pub type LayerId = u64;

/// One surface on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub id: LayerId,
    /// Where the layer goes on the output, in physical pixels.
    pub dst: Rectangle<i32, Physical>,
    /// Source crop in buffer pixels (`wp_viewporter` source, buffer scale applied).
    pub src: Rectangle<f64, BufferCoords>,
    /// Size of the attached buffer in pixels.
    pub buffer_size: Size<i32, BufferCoords>,
    /// The buffer has no alpha, or its opaque region covers the whole surface.
    pub opaque: bool,
    /// A `wp_single_pixel_buffer_v1`: the layer is this colour (premultiplied RGBA, 0..1)
    /// over `dst`, with no pixels to copy. KWin's nested output background is one.
    pub solid: Option<[f32; 4]>,
}

/// The pixels of a `wl_shm` buffer, valid for the duration of [`Presenter::layer`].
#[derive(Debug)]
pub struct ShmContent<'a> {
    /// `stride × height` bytes, starting at the buffer's first pixel.
    pub data: &'a [u8],
    pub width: i32,
    pub height: i32,
    pub stride: i32,
    pub format: wl_shm::Format,
    /// Changed rectangles since the presenter last saw this layer, in buffer pixels.
    /// The whole buffer the first time a layer is seen.
    pub damage: &'a [Rectangle<i32, BufferCoords>],
}

/// Puts layers on screen (Android: `ASurfaceControl`; devhost: a framebuffer).
pub trait Presenter {
    /// A frame starts. `output` is the output size in physical pixels.
    fn begin(&mut self, output: Size<i32, Physical>);
    /// One visible layer; called bottom to top, so the call order is the z-order.
    /// `content` is `None` when the pixels did not change (only the geometry may have).
    ///
    /// Returns whether the content was taken. `false` (e.g. every buffer of the layer is still
    /// held by the display) keeps the damage: the same pixels come again in the next frame.
    fn layer(&mut self, layer: &Layer, content: Option<ShmContent<'_>>) -> bool;
    /// The frame is complete. Layers not passed since [`Presenter::begin`] are gone.
    /// Returns whether anything was submitted.
    fn end(&mut self) -> bool;
}

/// Per-surface bookkeeping, stored in the surface's data map.
struct SurfaceLayer {
    id: LayerId,
    /// The last commit the presenter received the content of.
    seen: Option<CommitCounter>,
}

static NEXT_LAYER_ID: AtomicU64 = AtomicU64::new(1);

fn surface_layer(states: &SurfaceData) -> &Mutex<SurfaceLayer> {
    states.data_map.insert_if_missing_threadsafe(|| {
        Mutex::new(SurfaceLayer {
            id: NEXT_LAYER_ID.fetch_add(1, Ordering::Relaxed),
            seen: None,
        })
    });
    states.data_map.get::<Mutex<SurfaceLayer>>().unwrap()
}

/// Offset of the xdg window geometry inside the surface (client-side shadows), logical.
fn geometry_offset(surface: &WlSurface) -> Point<i32, Logical> {
    with_states(surface, |states| {
        states
            .cached_state
            .get::<SurfaceCachedState>()
            .current()
            .geometry
            .map(|g| g.loc)
            .unwrap_or_default()
    })
}

/// Root surfaces bottom to top, with their location on the output (logical).
fn roots(state: &State) -> Vec<(WlSurface, Point<i32, Logical>)> {
    let mut out = Vec::with_capacity(state.toplevels.len() + state.popups.len());
    for t in &state.toplevels {
        // Fullscreen: the window geometry fills the output from the origin.
        let s = t.wl_surface();
        out.push((s.clone(), Point::default() - geometry_offset(s)));
    }
    for p in &state.popups {
        let Some(parent) = p.get_parent_surface() else {
            continue;
        };
        let Some(parent_loc) = out.iter().find(|(s, _)| *s == parent).map(|(_, l)| *l) else {
            continue;
        };
        let geometry = p.with_pending_state(|s| s.geometry);
        let s = p.wl_surface();
        let loc = parent_loc + geometry_offset(&parent) + geometry.loc - geometry_offset(s);
        out.push((s.clone(), loc));
    }
    out
}

/// The surface-tree filter shared by rendering and hit testing: mapped surfaces only, and
/// children inherit their parent's location plus their subsurface offset.
fn descend(
    states: &SurfaceData,
    parent_loc: &Point<i32, Logical>,
) -> TraversalAction<Point<i32, Logical>> {
    let Some(data) = states.data_map.get::<RendererSurfaceStateUserData>() else {
        return TraversalAction::SkipChildren;
    };
    let data = data.lock().unwrap();
    match (data.buffer(), data.view()) {
        (Some(_), Some(view)) => TraversalAction::DoChildren(*parent_loc + view.offset),
        _ => TraversalAction::SkipChildren,
    }
}

/// Renders one frame if anything changed. See [`crate::Compositor::render`].
pub(crate) fn render<P: Presenter + ?Sized>(
    state: &mut State,
    presenter: &mut P,
    stats: &mut Stats,
) -> bool {
    if !state.dirty {
        return false;
    }
    let scale = state.scale;
    let mut feedback = Vec::new();
    let mut retry = false;
    presenter.begin(state.physical_size);
    for (root, loc) in roots(state) {
        with_surface_tree_upward(
            &root,
            loc,
            |_, states, parent_loc| descend(states, parent_loc),
            |_, states, parent_loc| {
                let Some(data) = states.data_map.get::<RendererSurfaceStateUserData>() else {
                    return;
                };
                let data = data.lock().unwrap();
                let (Some(buffer), Some(view), Some(buffer_size), Some(surface_size)) = (
                    data.buffer(),
                    data.view(),
                    buffer_size(&data),
                    data.buffer_size(),
                ) else {
                    return;
                };
                let mut sl = surface_layer(states).lock().unwrap();
                let loc = *parent_loc + view.offset;
                let src = view.src.to_buffer(
                    data.buffer_scale() as f64,
                    data.buffer_transform(),
                    &surface_size.to_f64(),
                );
                let mut dst: Rectangle<i32, Physical> = Rectangle::new(loc, view.dst)
                    .to_f64()
                    .to_physical(scale)
                    .to_i32_round();
                // KWin renders logical × scale itself; its buffer may be a pixel off the
                // surface because of rounding. Present it 1:1 instead of resampling (§6.6).
                let whole = src.loc == Point::default() && src.size == buffer_size.to_f64();
                if whole
                    && (dst.size.w - buffer_size.w).abs() <= 1
                    && (dst.size.h - buffer_size.h).abs() <= 1
                {
                    dst.size = (buffer_size.w, buffer_size.h).into();
                }
                let solid = get_single_pixel_buffer(buffer).ok().map(|b| b.rgba32f());
                let opaque = solid.is_some_and(|c| c[3] >= 1.0)
                    || data.opaque_regions().is_some_and(|r| {
                        r.iter()
                            .any(|r| r.loc == Point::default() && r.size == view.dst)
                    });
                let layer = Layer {
                    id: sl.id,
                    dst,
                    src,
                    buffer_size,
                    opaque,
                    solid,
                };
                let damage: Vec<Rectangle<i32, BufferCoords>> =
                    data.damage_since(sl.seen).iter().copied().collect();
                let taken = if damage.is_empty() || solid.is_some() {
                    presenter.layer(&layer, None);
                    true
                } else {
                    let taken = shm::with_content(buffer, &damage, |content| {
                        presenter.layer(&layer, Some(content))
                    });
                    match taken {
                        Some(true) => {
                            stats.layer_updates += 1;
                            stats.damaged_px += damage
                                .iter()
                                .map(|r| (r.size.w.max(0) as u64) * (r.size.h.max(0) as u64))
                                .sum::<u64>();
                            true
                        }
                        Some(false) => false,
                        None => {
                            // Not an shm buffer (no dmabuf global is advertised) or a bad pool.
                            presenter.layer(&layer, None);
                            true
                        }
                    }
                };
                if !taken {
                    // Same damage again next frame; its feedback waits for that frame.
                    retry = true;
                    return;
                }
                sl.seen = Some(data.current_commit());
                feedback.append(
                    &mut states
                        .cached_state
                        .get::<PresentationFeedbackCachedState>()
                        .current()
                        .callbacks,
                );
            },
            |_, _, _| true,
        );
    }
    let submitted = presenter.end();
    state.pending_feedback.append(&mut feedback);
    state.retry = retry;
    submitted
}

fn buffer_size(
    data: &smithay::backend::renderer::utils::RendererSurfaceState,
) -> Option<Size<i32, BufferCoords>> {
    let size = data.buffer_size()?;
    Some(size.to_buffer(data.buffer_scale(), data.buffer_transform()))
}

/// Sends frame callbacks to every mapped surface.
pub(crate) fn frame_callbacks(state: &mut State, time: Duration) {
    let ms = time.as_millis() as u32;
    for (root, loc) in roots(state) {
        with_surface_tree_upward(
            &root,
            loc,
            |_, states, parent_loc| descend(states, parent_loc),
            |_, states, _| {
                for cb in states
                    .cached_state
                    .get::<SurfaceAttributes>()
                    .current()
                    .frame_callbacks
                    .drain(..)
                {
                    cb.done(ms);
                }
            },
            |_, _, _| true,
        );
    }
}

/// `wp_presentation_feedback.presented` for the commits of one frame.
pub(crate) fn present_feedback(
    state: &State,
    feedback: Vec<PresentationFeedbackCallback>,
    time: Duration,
    refresh: Duration,
    seq: u64,
    hw_clock: bool,
) {
    let mut kind =
        wp_presentation_feedback::Kind::Vsync | wp_presentation_feedback::Kind::HwCompletion;
    if hw_clock {
        kind |= wp_presentation_feedback::Kind::HwClock;
    }
    for fb in feedback {
        fb.presented(&state.output, time, Refresh::Fixed(refresh), seq, kind);
    }
}

/// `wp_presentation_feedback.discarded` for the commits of one frame.
pub(crate) fn discard_feedback(feedback: Vec<PresentationFeedbackCallback>) {
    for fb in feedback {
        fb.discarded();
    }
}

/// The topmost surface accepting input at `point` (logical), with that surface's location.
pub(crate) fn surface_under(
    state: &State,
    point: Point<f64, Logical>,
) -> Option<(WlSurface, Point<f64, Logical>)> {
    let mut found = None;
    let done = std::cell::Cell::new(false);
    for (root, loc) in roots(state).into_iter().rev() {
        with_surface_tree_downward(
            &root,
            loc,
            |_, states, parent_loc| descend(states, parent_loc),
            |surface, states, parent_loc| {
                if found.is_some() {
                    return;
                }
                let Some(data) = states.data_map.get::<RendererSurfaceStateUserData>() else {
                    return;
                };
                let Some(view) = data.lock().unwrap().view() else {
                    return;
                };
                let loc = *parent_loc + view.offset;
                let local = point - loc.to_f64();
                if local.x < 0.0
                    || local.y < 0.0
                    || local.x >= view.dst.w as f64
                    || local.y >= view.dst.h as f64
                {
                    return;
                }
                let accepts = states
                    .cached_state
                    .get::<SurfaceAttributes>()
                    .current()
                    .input_region
                    .as_ref()
                    .is_none_or(|r| r.contains(local.to_i32_floor()));
                if accepts {
                    found = Some((surface.clone(), loc.to_f64()));
                    done.set(true);
                }
            },
            |_, _, _| !done.get(),
        );
        if found.is_some() {
            break;
        }
    }
    found
}

/// The root surface (toplevel or popup) of a surface tree.
pub(crate) fn root_of(surface: &WlSurface) -> WlSurface {
    let mut s = surface.clone();
    while let Some(parent) = get_parent(&s) {
        s = parent;
    }
    s
}
