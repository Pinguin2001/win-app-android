//! `ASurfaceControl` presenter (SPEC §6.6): every compositor layer is a child surface control
//! of the `SurfaceView`'s window with its own damage-copy `AHardwareBuffer` swapchain; one
//! `ASurfaceTransaction` per frame sets buffers, damage, geometry and z-order, and the
//! hardware composer does the composition.
#![allow(unsafe_code)]

use std::collections::HashMap;
use std::ffi::c_void;
use std::os::fd::{AsFd, OwnedFd};
use std::sync::{Arc, Mutex};

use burrow_compositor::{
    Cursor, CursorImage, Layer, LayerId, Physical, Presenter, ShmContent, ShmFormat, Size,
};

use crate::ndk::{
    self, AHARDWAREBUFFER_FORMAT_R8G8B8A8_UNORM, AHARDWAREBUFFER_FORMAT_R8G8B8X8_UNORM, ARect,
    ASurfaceTransactionStats, HardwareBuffer, NativeWindow, SurfaceControl, Transaction,
    WriteTimes,
};
use crate::pacing::Cadence;
use crate::swapchain::{Rect, Swapchain, copy_rects};

/// A transaction the display finished with: release fences per surface control, and when it
/// reached the screen.
pub struct Completion {
    pub seq: u64,
    pub releases: Vec<(usize, Option<OwnedFd>)>,
    pub present: Present,
}

/// When a transaction's frame reached the screen.
pub enum Present {
    /// The present fence signalled at this `CLOCK_MONOTONIC` time (ns).
    At(u64),
    /// The present fence has not signalled yet: wait for it.
    Pending(OwnedFd),
    /// No present fence (or a broken one): only the Choreographer estimate is known.
    Unknown,
}

/// The compositor thread's looper, as other threads see it.
pub struct LooperRef(pub *mut ndk::ALooper);

// SAFETY: ALooper_wake may be called from any thread; the pointer is only used under the
// `Shared::looper` mutex, and cleared under it before the looper is released.
unsafe impl Send for LooperRef {}

/// State shared with the UI thread and the binder threads that run OnComplete callbacks.
pub struct Shared {
    pub looper: Mutex<Option<LooperRef>>,
    pub completions: Mutex<Vec<Completion>>,
}

impl Shared {
    pub fn wake(&self) {
        // The lock is held across the wake, so the compositor thread cannot release the
        // looper in between (it clears it under the same lock first).
        if let Ok(guard) = self.looper.lock()
            && let Some(l) = guard.as_ref()
        {
            // SAFETY: the looper is alive while it is stored here (see LooperRef).
            unsafe { ndk::ALooper_wake(l.0) }
        }
    }

    /// Clears the looper; after this returns no thread wakes it any more.
    pub fn clear_looper(&self) {
        if let Ok(mut guard) = self.looper.lock() {
            *guard = None;
        }
    }
}

struct CompleteCtx {
    seq: u64,
    shared: Arc<Shared>,
}

/// OnComplete callback; runs on a binder thread.
unsafe extern "C" fn on_complete(context: *mut c_void, stats: *mut ASurfaceTransactionStats) {
    // SAFETY: `context` is the Box leaked in `end()` for exactly this callback, which the
    // platform calls once.
    let ctx = unsafe { Box::from_raw(context.cast::<CompleteCtx>()) };
    // SAFETY: `stats` is valid for the duration of this callback.
    let releases = unsafe { ndk::release_fences(stats) };
    // SAFETY: as above.
    let present = match unsafe { ndk::present_fence(stats) } {
        None => Present::Unknown,
        Some(fd) => match ndk::fence_state(fd.as_fd()) {
            ndk::FenceState::Signaled(ns) => Present::At(ns),
            ndk::FenceState::Pending => Present::Pending(fd),
            ndk::FenceState::Error => Present::Unknown,
        },
    };
    if let Ok(mut q) = ctx.shared.completions.lock() {
        q.push(Completion {
            seq: ctx.seq,
            releases,
            present,
        });
    }
    ctx.shared.wake();
}

struct AndroidLayer {
    /// `None` while there is no display surface.
    sc: Option<SurfaceControl>,
    chain: Swapchain<HardwareBuffer, OwnedFd>,
    /// Geometry and z last sent for the current `sc`.
    sent: Option<(Layer, i32)>,
    /// Content cadence, for the layer's frame-rate vote.
    cadence: Cadence,
    /// The surface control is a buffer-less colour layer (a single-pixel buffer).
    solid: bool,
}

/// The host-drawn cursor (SPEC §6.8): shown only while touch drives the pointer (touchpad
/// mode), where Android shows no pointer of its own. A mouse uses the system `PointerIcon`.
struct CursorBuffer {
    buffer: HardwareBuffer,
    /// Buffer size in pixels.
    pixels: (i32, i32),
    /// On-screen size and hotspot, physical pixels.
    size: (i32, i32),
    hotspot: (i32, i32),
}

#[derive(Default)]
struct SoftCursor {
    sc: Option<SurfaceControl>,
    /// The image as an AHB, with its buffer size, on-screen size and hotspot. A new image gets
    /// a new buffer (cursor changes are rare), so a buffer on screen is never written.
    image: Option<CursorBuffer>,
    /// The image must be set on the surface control.
    image_dirty: bool,
    /// Wanted: visible at this pointer position (physical pixels).
    want: Option<(i32, i32)>,
    /// Last applied visibility and position.
    applied: Option<(i32, i32)>,
}

/// Buffers waiting for release, per transaction: (surface control, layer, generation, index).
type PendingReleases = Vec<(usize, LayerId, u64, usize)>;

pub struct AndroidPresenter {
    window: Option<NativeWindow>,
    root: Option<SurfaceControl>,
    root_shown: bool,
    layers: HashMap<LayerId, AndroidLayer>,
    txn: Option<Transaction>,
    ops: usize,
    frame: Vec<LayerId>,
    pending: HashMap<u64, PendingReleases>,
    this_frame: PendingReleases,
    seq: u64,
    shared: Arc<Shared>,
    /// Choreographer vsync id of the frame being built (`setFrameTimeline`).
    pub vsync_id: Option<i64>,
    /// Transactions applied whose OnComplete has not arrived.
    pub in_flight: usize,
    pub copied_px: u64,
    /// Time spent writing AHBs (fence wait, lock, copy, unlock) since the host reset it.
    pub times: WriteTimes,
    /// Highest frame-rate vote (thermal cap).
    rate_cap: Option<f32>,
    cursor: SoftCursor,
}

impl AndroidPresenter {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self {
            window: None,
            root: None,
            root_shown: false,
            layers: HashMap::new(),
            txn: None,
            ops: 0,
            frame: Vec::new(),
            pending: HashMap::new(),
            this_frame: Vec::new(),
            seq: 0,
            shared,
            vsync_id: None,
            in_flight: 0,
            copied_px: 0,
            times: WriteTimes::default(),
            rate_cap: None,
            cursor: SoftCursor::default(),
        }
    }

    /// The pointer's look for the software cursor; `scale` draws the host arrow for named
    /// shapes (the system has the names, but its pointer cannot be shown for touch).
    pub fn set_cursor_image(&mut self, cursor: &Cursor, scale: f64) {
        let arrow;
        let image = match cursor {
            Cursor::Hidden => None,
            Cursor::Image(i) => Some(i),
            Cursor::Named(_) => {
                arrow = CursorImage::arrow(scale);
                Some(&arrow)
            }
        };
        self.cursor.image = image.and_then(|i| {
            let buffer = HardwareBuffer::allocate(
                i.width as u32,
                i.height as u32,
                AHARDWAREBUFFER_FORMAT_R8G8B8A8_UNORM,
            )?;
            let row = i.width as usize * 4;
            let all = ARect {
                left: 0,
                top: 0,
                right: i.width,
                bottom: i.height,
            };
            buffer.write(None, all, |dst| {
                let stride = buffer.stride as usize * 4;
                for (y, src) in i.rgba.chunks_exact(row).enumerate() {
                    dst[y * stride..y * stride + row].copy_from_slice(src);
                }
            })?;
            Some(CursorBuffer {
                buffer,
                pixels: (i.width, i.height),
                size: i.size,
                hotspot: i.hotspot,
            })
        });
        self.cursor.image_dirty = true;
        self.cursor.applied = None;
    }

    /// Shows the software cursor at `pos` (physical pixels), or hides it with `None`. Applied
    /// at once in its own small transaction: the cursor never waits for a client frame.
    pub fn move_cursor(&mut self, pos: Option<(f64, f64)>) {
        let c = &mut self.cursor;
        c.want = pos.map(|(x, y)| (x.round() as i32, y.round() as i32));
        if c.want == c.applied && !c.image_dirty {
            return;
        }
        let Some(root) = &self.root else { return };
        if c.sc.is_none() {
            if c.want.is_none() {
                return;
            }
            c.sc = root.child("burrow-cursor");
            c.image_dirty = true;
        }
        let (Some(sc), Some(t)) = (&c.sc, Transaction::new()) else {
            return;
        };
        match (c.want, &c.image) {
            (Some((x, y)), Some(img)) => {
                if c.image_dirty {
                    t.buffer(sc, &img.buffer);
                    t.scale(
                        sc,
                        img.size.0 as f32 / img.pixels.0 as f32,
                        img.size.1 as f32 / img.pixels.1 as f32,
                    );
                    t.z_order(sc, i32::MAX);
                    c.image_dirty = false;
                }
                t.position(sc, x - img.hotspot.0, y - img.hotspot.1);
                t.show(sc);
            }
            _ => t.hide(sc),
        }
        t.apply();
        c.applied = c.want;
    }

    /// The sequence number of the last transaction `end` applied.
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// Caps every layer's frame-rate vote (thermal pressure), or lifts the cap.
    pub fn set_rate_cap(&mut self, cap: Option<f32>) {
        if cap != self.rate_cap {
            self.rate_cap = cap;
            for l in self.layers.values_mut() {
                l.cadence.reset_vote();
            }
        }
    }

    pub fn attached(&self) -> bool {
        self.root.is_some()
    }

    /// A new display surface: layers are recreated on it at the next frame, from the buffers
    /// they already hold.
    pub fn attach(&mut self, window: NativeWindow) -> bool {
        self.detach();
        let Some(root) = SurfaceControl::from_window(&window, "burrow") else {
            ndk::log(
                ndk::ANDROID_LOG_WARN,
                "ASurfaceControl_createFromWindow failed",
            );
            return false;
        };
        self.root = Some(root);
        self.root_shown = false;
        self.window = Some(window);
        true
    }

    /// The display surface is going away: drop every surface control on it.
    pub fn detach(&mut self) {
        if let Some(root) = &self.root
            && let Some(t) = Transaction::new()
        {
            for l in self.layers.values() {
                if let Some(sc) = &l.sc {
                    t.remove(sc);
                }
            }
            if let Some(sc) = &self.cursor.sc {
                t.remove(sc);
            }
            t.remove(root);
            t.apply();
        }
        for l in self.layers.values_mut() {
            l.sc = None;
            l.sent = None;
            l.chain.reset_display();
        }
        self.cursor.sc = None;
        self.cursor.applied = None;
        self.pending.clear();
        self.in_flight = 0;
        self.root = None;
        self.window = None;
    }

    /// Applies the release fences of a finished transaction.
    pub fn complete(&mut self, c: Completion) {
        self.in_flight = self.in_flight.saturating_sub(1);
        let Some(list) = self.pending.remove(&c.seq) else {
            return;
        };
        let mut fences: HashMap<usize, Option<OwnedFd>> = c.releases.into_iter().collect();
        for (sc, id, generation, index) in list {
            let fence = fences.remove(&sc).flatten();
            if let Some(l) = self.layers.get_mut(&id) {
                l.chain.released(generation, index, fence);
            }
        }
    }
}

fn arect(r: &Rect) -> ARect {
    ARect {
        left: r.loc.x,
        top: r.loc.y,
        right: r.loc.x + r.size.w,
        bottom: r.loc.y + r.size.h,
    }
}

fn bounds(rects: &[Rect]) -> ARect {
    let mut b = rects[0];
    for r in &rects[1..] {
        b = b.merge(*r);
    }
    arect(&b)
}

impl Presenter for AndroidPresenter {
    fn begin(&mut self, _output: Size<i32, Physical>) {
        self.frame.clear();
        self.this_frame.clear();
        self.ops = 0;
    }

    fn layer(&mut self, layer: &Layer, content: Option<ShmContent<'_>>) -> bool {
        let z = self.frame.len() as i32;
        self.frame.push(layer.id);
        let Some(root) = &self.root else { return false };
        let l = self.layers.entry(layer.id).or_insert_with(|| AndroidLayer {
            sc: None,
            chain: Swapchain::default(),
            sent: None,
            cadence: Cadence::default(),
            solid: layer.solid.is_some(),
        });
        if l.solid != layer.solid.is_some() {
            // Buffer ↔ colour: a fresh surface control, so no stale buffer or colour shows.
            if self.txn.is_none() {
                self.txn = Transaction::new();
            }
            if let (Some(sc), Some(t)) = (l.sc.take(), &self.txn) {
                t.remove(&sc);
            }
            l.sent = None;
            l.chain.reset_display();
            l.solid = layer.solid.is_some();
        }
        let fresh = l.sc.is_none();
        if fresh {
            l.sc = root.child(&format!("burrow-layer-{}", layer.id));
            l.cadence.reset_vote();
        }
        let Some(sc) = &l.sc else { return false };
        if self.txn.is_none() {
            self.txn = Transaction::new();
        }
        let Some(t) = self.txn.as_ref() else {
            return false;
        };
        if fresh {
            t.show(sc);
            // Back on a new display surface: show what the layer already holds.
            if content.is_none()
                && let Some(front) = l.chain.front()
            {
                t.buffer(sc, front);
            }
            self.ops += 1;
        }

        if let Some(rgba) = layer.solid {
            if l.sent != Some((*layer, z)) {
                // The single-pixel value is premultiplied; setColor takes straight alpha.
                let a = rgba[3];
                let straight = |v: f32| if a > 0.0 { (v / a).min(1.0) } else { 0.0 };
                t.color(
                    sc,
                    [straight(rgba[0]), straight(rgba[1]), straight(rgba[2]), a],
                );
                t.position(sc, layer.dst.loc.x, layer.dst.loc.y);
                // A colour layer's bounds are its crop, in layer pixels (no buffer to scale).
                t.crop(
                    sc,
                    ARect {
                        left: 0,
                        top: 0,
                        right: layer.dst.size.w,
                        bottom: layer.dst.size.h,
                    },
                );
                t.scale(sc, 1.0, 1.0);
                t.z_order(sc, z);
                l.sent = Some((*layer, z));
                self.ops += 1;
            }
            return true;
        }

        let mut taken = true;
        if let Some(c) = content {
            let opaque_format = matches!(c.format, ShmFormat::Xrgb8888 | ShmFormat::Xbgr8888);
            let swap_rb = matches!(c.format, ShmFormat::Argb8888 | ShmFormat::Xrgb8888);
            let format = if opaque_format {
                AHARDWAREBUFFER_FORMAT_R8G8B8X8_UNORM
            } else {
                AHARDWAREBUFFER_FORMAT_R8G8B8A8_UNORM
            };
            let size = (c.width, c.height);
            let generation_before = l.chain.generation();
            match l.chain.acquire(size, format, c.damage, || {
                HardwareBuffer::allocate(c.width as u32, c.height as u32, format)
            }) {
                None => taken = false,
                Some(a) => {
                    let index = a.index;
                    let region = a.region;
                    let lock_rect = bounds(&region);
                    let src_stride = c.stride as usize;
                    let copied = a.buffer.write(a.fence, lock_rect, |dst| {
                        let dst_stride = a.buffer.stride as usize * 4;
                        copy_rects(c.data, src_stride, dst, dst_stride, size, &region, swap_rb)
                    });
                    let now = ndk::monotonic_ns();
                    match copied {
                        None => taken = false,
                        Some((n, times)) => {
                            self.times.fence_ns += times.fence_ns;
                            self.times.lock_ns += times.lock_ns;
                            self.times.copy_ns += times.copy_ns;
                            self.times.unlock_ns += times.unlock_ns;
                            self.copied_px += n;
                            t.buffer(sc, a.buffer);
                            let damage: Vec<ARect> = c.damage.iter().map(arect).collect();
                            t.damage(sc, &damage);
                            if let Some(hz) = l.cadence.update(now, self.rate_cap) {
                                t.frame_rate(sc, hz);
                            }
                            if l.chain.generation() != generation_before {
                                l.sent = None; // new buffer size: resend the geometry
                            }
                            if let Some(prev) = l.chain.presented(index, c.damage) {
                                self.this_frame.push((
                                    sc.as_ptr() as usize,
                                    layer.id,
                                    l.chain.generation(),
                                    prev,
                                ));
                            }
                            self.ops += 1;
                        }
                    }
                }
            }
        }

        if l.sent != Some((*layer, z)) {
            t.position(sc, layer.dst.loc.x, layer.dst.loc.y);
            let src = layer.src;
            t.crop(
                sc,
                ARect {
                    left: src.loc.x.round() as i32,
                    top: src.loc.y.round() as i32,
                    right: (src.loc.x + src.size.w).round() as i32,
                    bottom: (src.loc.y + src.size.h).round() as i32,
                },
            );
            let sx = if src.size.w > 0.0 {
                layer.dst.size.w as f64 / src.size.w
            } else {
                1.0
            };
            let sy = if src.size.h > 0.0 {
                layer.dst.size.h as f64 / src.size.h
            } else {
                1.0
            };
            t.scale(sc, sx as f32, sy as f32);
            t.opaque(sc, layer.opaque);
            t.z_order(sc, z);
            l.sent = Some((*layer, z));
            self.ops += 1;
        }
        taken
    }

    fn end(&mut self) -> bool {
        if self.txn.is_none() {
            self.txn = Transaction::new();
        }
        // Layers not in this frame are gone; their surface controls are dropped after apply.
        let gone: Vec<LayerId> = self
            .layers
            .keys()
            .filter(|id| !self.frame.contains(id))
            .copied()
            .collect();
        let mut removed = Vec::new();
        for id in gone {
            if let Some(l) = self.layers.remove(&id) {
                if let (Some(sc), Some(t)) = (&l.sc, &self.txn) {
                    t.remove(sc);
                    self.ops += 1;
                }
                removed.push(l);
            }
        }
        // Layers that stopped updating give up their frame-rate vote.
        let now = ndk::monotonic_ns();
        for l in self.layers.values_mut() {
            if let (Some(sc), Some(t)) = (&l.sc, &self.txn)
                && let Some(hz) = l.cadence.idle(now)
            {
                t.frame_rate(sc, hz);
                self.ops += 1;
            }
        }
        if !self.root_shown
            && let (Some(root), Some(t)) = (&self.root, &self.txn)
        {
            t.show(root);
            self.root_shown = true;
            self.ops += 1;
        }
        let Some(t) = self.txn.take() else {
            return false;
        };
        if self.ops == 0 {
            return false;
        }
        if let Some(id) = self.vsync_id.take() {
            t.frame_timeline(id);
        }
        self.seq += 1;
        let ctx = Box::into_raw(Box::new(CompleteCtx {
            seq: self.seq,
            shared: Arc::clone(&self.shared),
        }));
        // SAFETY: `on_complete` takes ownership of `ctx` and frees it exactly once.
        unsafe { t.on_complete(ctx.cast(), on_complete) };
        t.apply();
        self.pending
            .insert(self.seq, std::mem::take(&mut self.this_frame));
        self.in_flight += 1;
        drop(removed);
        true
    }
}
