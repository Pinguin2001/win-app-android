//! The compositor thread on Android (SPEC §6.6 Frame pacing, Threading) and its JNI surface
//! (`dev.burrow.jni.BurrowDisplay`).
//!
//! One thread owns an `ALooper` that waits on the Wayland sockets, Choreographer vsync
//! callbacks, commands from the UI thread and transaction completions from binder threads.
//! At each vsync where something changed it renders through the [`AndroidPresenter`] and
//! then releases the frame callbacks. While no display surface is attached nothing is
//! rendered and no frame callbacks go out, so clients idle (§6.6).
//!
//! Frames are timed: present fences give `wp_presentation_feedback` its real timestamps,
//! an ADPF session gets each frame's work duration, layers vote their content's frame rate,
//! and the per-frame numbers are logged every few seconds ([`FrameStats`]).
//!
//! The damage copy runs on this thread, not on a separate presenter thread: that hop is only
//! added if the logged copy times show it is needed (CLAUDE.md rule 6; docs/progress.md, M2).
#![allow(unsafe_code)]

use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::{c_int, c_void};
use std::fs::File;
use std::io::Write;
use std::os::fd::{AsFd, AsRawFd, IntoRawFd, OwnedFd};
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use burrow_compositor::{Compositor, Config, Cursor, FrameId};
use jni::EnvUnowned;
use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{Global, JByteBuffer, JClass, JObject, JString};
use jni::sys::{jboolean, jfloat, jint, jlong};

use crate::cursor_wire::{CURSOR_HEADER, CURSOR_NONE, encode_cursor};
use crate::input::{self, PointerUpdate, RECORD, RING_BYTES, RingMemory};
use crate::ndk::{self, NativeWindow};
use crate::pacing::{FrameStats, thermal_cap};
use crate::presenter::{AndroidPresenter, Present, Shared};

/// Requests from the UI thread.
enum Cmd {
    Attach(NativeWindow, mpsc::SyncSender<bool>),
    Detach(mpsc::SyncSender<()>),
    Resize(i32, i32, f64),
    Layout(String, String, mpsc::SyncSender<bool>),
    Stop,
}

/// The input ring in the Java direct buffer `InputRing` allocated (see [`input`]).
struct RawRing(*mut u8);

// SAFETY: the buffer is kept alive by the Handle's global reference until the compositor
// thread has been joined; all shared fields are accessed through atomics.
unsafe impl Send for RawRing {}

impl RawRing {
    fn word(&self, offset: usize) -> &AtomicU32 {
        // SAFETY: `offset` is one of the 4-aligned header offsets inside the RING_BYTES buffer
        // (checked at start, base 8-aligned); the producer only accesses it atomically too.
        unsafe { AtomicU32::from_ptr(self.0.add(offset).cast()) }
    }
}

impl RingMemory for RawRing {
    fn tail(&self) -> u32 {
        self.word(input::TAIL_OFFSET).load(Ordering::Acquire)
    }
    fn head(&self) -> u32 {
        self.word(input::HEAD_OFFSET).load(Ordering::Relaxed)
    }
    fn set_head(&self, head: u32) {
        self.word(input::HEAD_OFFSET).store(head, Ordering::Release)
    }
    fn dropped(&self) -> u32 {
        self.word(input::DROPPED_OFFSET).load(Ordering::Relaxed)
    }
    fn record(&self, index: u32) -> [u8; RECORD] {
        let slot = (index % input::CAPACITY) as usize;
        let mut r = [0u8; RECORD];
        // SAFETY: the slot is inside the buffer; the producer finished writing it before its
        // release store of `tail`, which `drain` acquired, and does not write it again before
        // our release store of `head` passes it.
        unsafe {
            std::ptr::copy_nonoverlapping(
                self.0.add(input::HEADER + slot * RECORD),
                r.as_mut_ptr(),
                RECORD,
            )
        };
        r
    }
}

/// The newest cursor for the UI thread (`PointerIcon`), announced through an eventfd that the
/// main looper watches.
struct CursorSlot {
    latest: Mutex<Option<Cursor>>,
    event: File,
}

impl CursorSlot {
    fn publish(&self, cursor: Cursor) {
        if let Ok(mut l) = self.latest.lock() {
            *l = Some(cursor);
        }
        let _ = (&self.event).write(&1u64.to_ne_bytes());
    }
}

struct Handle {
    tx: Sender<Cmd>,
    shared: Arc<Shared>,
    cursor: Arc<CursorSlot>,
    thread: Option<JoinHandle<()>>,
    /// Keeps the ring's direct buffer alive; dropped only after the thread is joined.
    _ring: Global<JByteBuffer<'static>>,
}

impl Handle {
    fn send(&self, cmd: Cmd) {
        if self.tx.send(cmd).is_ok() {
            self.shared.wake();
        }
    }
}

static DISPLAYS: LazyLock<Mutex<HashMap<i64, Handle>>> = LazyLock::new(Default::default);
static NEXT_ID: AtomicI64 = AtomicI64::new(1);

/// The latest vsync, written by the Choreographer callback (on this thread, inside pollOnce).
#[derive(Default)]
struct VsyncSlot {
    vsync: Cell<Option<Vsync>>,
}

#[derive(Clone, Copy)]
struct Vsync {
    id: i64,
    expected_present_ns: i64,
}

unsafe extern "C" fn on_vsync(
    data: *const ndk::AChoreographerFrameCallbackData,
    user: *mut c_void,
) {
    // SAFETY: `user` is the VsyncSlot owned by `run`, which outlives every callback (callbacks
    // only run inside its ALooper_pollOnce); `data` is valid during the callback.
    unsafe {
        let slot = &*user.cast::<VsyncSlot>();
        let i = ndk::AChoreographerFrameCallbackData_getPreferredFrameTimelineIndex(data);
        slot.vsync.set(Some(Vsync {
            id: ndk::AChoreographerFrameCallbackData_getFrameTimelineVsyncId(data, i),
            expected_present_ns:
                ndk::AChoreographerFrameCallbackData_getFrameTimelineExpectedPresentationTimeNanos(
                    data, i,
                ),
        }));
    }
}

const IDENT_WAYLAND: c_int = 1;
const IDENT_FENCE: c_int = 2;
/// Frames whose present time is still awaited; older ones are given up (a lost callback).
const MAX_TIMED: usize = 16;
/// How often the thermal headroom is read (the service answers at most once a second).
const THERMAL_PERIOD_NS: u64 = 2_000_000_000;

/// A submitted frame waiting for its present time.
struct Timed {
    feedback: Option<FrameId>,
    /// When the work for it started (the vsync wake).
    start_ns: u64,
    /// The Choreographer's expected present time.
    expected_ns: u64,
}

/// Present-time bookkeeping between `apply` and the present fence.
#[derive(Default)]
struct Timing {
    frames: HashMap<u64, Timed>,
    /// Present fences not signalled yet, by transaction, registered with the looper.
    fences: Vec<(u64, OwnedFd)>,
    stats: FrameStats,
    refresh_ns: u64,
}

impl Timing {
    fn submitted(&mut self, compositor: &mut Compositor, seq: u64, timed: Timed) {
        self.frames.insert(seq, timed);
        while self.frames.len() > MAX_TIMED {
            let Some(&oldest) = self.frames.keys().min() else {
                break;
            };
            if let Some(f) = self.frames.remove(&oldest).and_then(|t| t.feedback) {
                compositor.discarded(f);
            }
        }
    }

    /// A transaction completed: its present time is known, or must be waited for.
    fn completed(
        &mut self,
        compositor: &mut Compositor,
        looper: *mut ndk::ALooper,
        seq: u64,
        present: Present,
    ) {
        match present {
            Present::At(ns) => self.presented(compositor, seq, Some(ns)),
            Present::Unknown => self.presented(compositor, seq, None),
            Present::Pending(fd) => {
                // SAFETY: the fd stays open while it is in `fences`; removed before it closes.
                unsafe {
                    ndk::ALooper_addFd(
                        looper,
                        fd.as_raw_fd(),
                        IDENT_FENCE,
                        ndk::ALOOPER_EVENT_INPUT,
                        std::ptr::null(),
                        std::ptr::null_mut(),
                    )
                };
                self.fences.push((seq, fd));
            }
        }
    }

    /// Checks the waiting present fences (non-blocking).
    fn poll_fences(&mut self, compositor: &mut Compositor, looper: *mut ndk::ALooper) {
        let mut i = 0;
        while i < self.fences.len() {
            let state = ndk::fence_state(self.fences[i].1.as_fd());
            if state == ndk::FenceState::Pending {
                i += 1;
                continue;
            }
            let (seq, fd) = self.fences.swap_remove(i);
            // SAFETY: removing the fd added in `completed`, before it is closed.
            unsafe { ndk::ALooper_removeFd(looper, fd.as_raw_fd()) };
            let ns = match state {
                ndk::FenceState::Signaled(ns) => Some(ns),
                _ => None,
            };
            self.presented(compositor, seq, ns);
        }
    }

    fn presented(&mut self, compositor: &mut Compositor, seq: u64, present_ns: Option<u64>) {
        let Some(t) = self.frames.remove(&seq) else {
            return;
        };
        let time = present_ns.unwrap_or(t.expected_ns);
        if let Some(f) = t.feedback {
            compositor.presented(f, Duration::from_nanos(time), present_ns.is_some());
        }
        let late = present_ns.is_some_and(|ns| ns > t.expected_ns + self.refresh_ns / 2);
        self.stats
            .presented(present_ns.map(|ns| ns.saturating_sub(t.start_ns)), late);
    }

    /// Drops every waiting fence (the looper is going away).
    fn clear(&mut self, looper: *mut ndk::ALooper) {
        for (_, fd) in self.fences.drain(..) {
            // SAFETY: removing fds added in `completed`, before they are closed.
            unsafe { ndk::ALooper_removeFd(looper, fd.as_raw_fd()) };
        }
        self.frames.clear();
    }
}
/// At most this many transactions waiting for OnComplete before a frame is skipped.
const MAX_IN_FLIGHT: usize = 2;

fn run(
    config: Config,
    rx: Receiver<Cmd>,
    shared: Arc<Shared>,
    ring: RawRing,
    cursor_slot: Arc<CursorSlot>,
    started: mpsc::SyncSender<Result<(), String>>,
) {
    // SAFETY: prepares (or returns) this thread's looper; we take our own reference.
    let looper = unsafe { ndk::ALooper_prepare(ndk::ALOOPER_PREPARE_ALLOW_NON_CALLBACKS) };
    // SAFETY: `looper` is this thread's live looper.
    unsafe { ndk::ALooper_acquire(looper) };
    if let Ok(mut l) = shared.looper.lock() {
        *l = Some(crate::presenter::LooperRef(looper));
    }

    let mut compositor = match Compositor::new(&config) {
        Ok(c) => c,
        Err(e) => {
            let _ = started.send(Err(e.to_string()));
            shared.clear_looper();
            // SAFETY: paired with the acquire above.
            unsafe { ndk::ALooper_release(looper) };
            return;
        }
    };
    let fds: Vec<c_int> = compositor
        .poll_fds()
        .iter()
        .map(|fd| fd.as_raw_fd())
        .collect();
    for &fd in &fds {
        // SAFETY: fd stays open while `compositor` lives; removed before it is dropped.
        unsafe {
            ndk::ALooper_addFd(
                looper,
                fd,
                IDENT_WAYLAND,
                ndk::ALOOPER_EVENT_INPUT,
                std::ptr::null(),
                std::ptr::null_mut(),
            )
        };
    }
    // SAFETY: called on a thread with a looper, as required.
    let choreographer = unsafe { ndk::AChoreographer_getInstance() };
    let slot = Box::new(VsyncSlot::default());
    let slot_ptr = (&*slot as *const VsyncSlot).cast_mut().cast::<c_void>();
    let mut presenter = AndroidPresenter::new(Arc::clone(&shared));
    let mut vsync_requested = false;
    // The software cursor is shown while touch drives the pointer (touchpad mode).
    let mut software_cursor = false;
    let mut dropped = 0;
    let refresh_ns = 1_000_000_000_000 / config.refresh_mhz.max(1000) as u64;
    let mut timing = Timing {
        refresh_ns,
        ..Timing::default()
    };
    // ADPF: the per-frame work all runs on this thread (copies included, for now).
    let hint = ndk::PerformanceHint::new(&[ndk::thread_id()], refresh_ns as i64);
    let thermal = ndk::Thermal::new();
    let mut thermal_checked = 0u64;
    let mut rate_cap = None;
    ndk::log(
        ndk::ANDROID_LOG_INFO,
        &format!(
            "frame pacing: {:.1} Hz, ADPF {}, thermal {}",
            1e9 / refresh_ns as f64,
            if hint.is_some() { "on" } else { "unavailable" },
            if thermal.is_some() {
                "on"
            } else {
                "unavailable"
            },
        ),
    );
    if !compositor.has_keyboard() {
        ndk::log(
            ndk::ANDROID_LOG_WARN,
            "no XKB data: no keyboard until a layout is set",
        );
    }
    let _ = started.send(Ok(()));
    ndk::log(
        ndk::ANDROID_LOG_INFO,
        &format!("compositor on {}", config.socket.display()),
    );

    'main: loop {
        // SAFETY: plain poll on this thread's looper; callbacks (vsync) run inside.
        unsafe {
            ndk::ALooper_pollOnce(
                -1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        let wake_ns = ndk::monotonic_ns();

        if let Err(e) = compositor.dispatch() {
            ndk::log(ndk::ANDROID_LOG_WARN, &format!("dispatch: {e}"));
        }
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                Cmd::Attach(window, reply) => {
                    let ok = presenter.attach(window);
                    compositor.request_frame();
                    let _ = reply.send(ok);
                }
                Cmd::Detach(reply) => {
                    presenter.detach();
                    let _ = reply.send(());
                }
                Cmd::Resize(w, h, scale) => {
                    compositor.set_output((w, h), scale, config.refresh_mhz)
                }
                Cmd::Layout(layout, variant, reply) => {
                    let r = compositor.set_keyboard_layout(&layout, &variant);
                    match &r {
                        Ok(()) => ndk::log(
                            ndk::ANDROID_LOG_INFO,
                            &format!("keyboard layout {layout}({variant})"),
                        ),
                        Err(e) => ndk::log(ndk::ANDROID_LOG_WARN, e),
                    }
                    let _ = reply.send(r.is_ok());
                }
                Cmd::Stop => break 'main,
            }
        }

        // Input: everything the UI thread queued since the last wake, in order.
        let mut update = PointerUpdate::default();
        input::drain(&ring, |ev| input::apply(&mut compositor, ev, &mut update));
        if ring.dropped() != dropped {
            dropped = ring.dropped();
            ndk::log(
                ndk::ANDROID_LOG_WARN,
                &format!("input ring full: {dropped} events dropped"),
            );
        }
        if let Some(sw) = update.moved {
            software_cursor = sw;
        }
        if update.touched {
            software_cursor = false;
        }
        if let Some(cursor) = compositor.take_cursor() {
            presenter.set_cursor_image(&cursor, compositor.scale());
            cursor_slot.publish(cursor);
        }
        presenter.move_cursor(software_cursor.then(|| compositor.pointer_location()));
        let done: Vec<_> = shared
            .completions
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default();
        for mut c in done {
            let present = std::mem::replace(&mut c.present, Present::Unknown);
            let seq = c.seq;
            presenter.complete(c);
            timing.completed(&mut compositor, looper, seq, present);
        }
        timing.poll_fences(&mut compositor, looper);

        if let Some(v) = slot.vsync.take() {
            vsync_requested = false;
            if presenter.attached() && presenter.in_flight < MAX_IN_FLIGHT {
                presenter.vsync_id = Some(v.id);
                presenter.times = ndk::WriteTimes::default();
                let px_before = presenter.copied_px;
                let submitted = compositor.render(&mut presenter);
                let expected_ns = v.expected_present_ns.max(0) as u64;
                let feedback = compositor.frame_done(Some(Duration::from_nanos(expected_ns)));
                let end_ns = ndk::monotonic_ns();
                if submitted {
                    let work_ns = end_ns.saturating_sub(wake_ns);
                    let w = presenter.times;
                    timing.stats.frame(
                        work_ns,
                        [w.fence_ns, w.lock_ns, w.copy_ns, w.unlock_ns],
                        presenter.copied_px - px_before,
                    );
                    if let Some(h) = &hint {
                        h.report(wake_ns as i64, work_ns as i64);
                    }
                    let timed = Timed {
                        feedback,
                        start_ns: wake_ns,
                        expected_ns,
                    };
                    timing.submitted(&mut compositor, presenter.seq(), timed);
                } else if let Some(f) = feedback {
                    // Nothing went to the display after all: the estimate is all there is.
                    compositor.presented(f, Duration::from_nanos(expected_ns), false);
                }
                if let Some(line) = timing.stats.report(end_ns) {
                    ndk::log(ndk::ANDROID_LOG_INFO, &line);
                }
                if let Some(th) = &thermal
                    && end_ns.saturating_sub(thermal_checked) >= THERMAL_PERIOD_NS
                {
                    thermal_checked = end_ns;
                    let headroom = th.headroom();
                    let cap = thermal_cap(headroom, rate_cap);
                    if cap != rate_cap {
                        ndk::log(
                            ndk::ANDROID_LOG_INFO,
                            &format!("thermal headroom {headroom:?}: frame-rate cap {cap:?}"),
                        );
                        rate_cap = cap;
                        presenter.set_rate_cap(cap);
                    }
                }
            } else if presenter.attached() {
                timing.stats.skipped();
            }
        }
        if presenter.attached() && compositor.needs_frame() && !vsync_requested {
            // SAFETY: `slot_ptr` points at `slot`, alive until after the loop; the callback
            // runs on this thread.
            unsafe { ndk::AChoreographer_postVsyncCallback(choreographer, on_vsync, slot_ptr) };
            vsync_requested = true;
        }
    }

    presenter.detach();
    timing.clear(looper);
    for &fd in &fds {
        // SAFETY: removing the fds added above, before the compositor closes them.
        unsafe { ndk::ALooper_removeFd(looper, fd) };
    }
    drop(compositor);
    shared.clear_looper();
    // SAFETY: paired with the acquire at the start.
    unsafe { ndk::ALooper_release(looper) };
    // A vsync callback still posted would point at `slot`: Choreographer callbacks only run in
    // this thread's pollOnce, which is never called again, so `slot` can go.
    drop(slot);
    ndk::log(ndk::ANDROID_LOG_INFO, "compositor stopped");
}

fn with_handle<T>(id: jlong, f: impl FnOnce(&Handle) -> T) -> Option<T> {
    DISPLAYS.lock().ok()?.get(&id).map(f)
}

/// `BurrowDisplay.start(socket, width, height, scale, refreshHz, repeatDelayMs, repeatRate,
/// ring): Long`: starts the compositor thread listening on `socket`, draining input from
/// `ring` (a direct ByteBuffer of `InputRing.BYTES`); returns a handle for the other calls.
// SAFETY: exported with the exact JNI name and signature of `BurrowDisplay.start`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowDisplay_start<'l>(
    mut unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    socket: JString<'l>,
    width: jint,
    height: jint,
    scale: jfloat,
    refresh_hz: jfloat,
    repeat_delay_ms: jint,
    repeat_rate: jint,
    ring: JByteBuffer<'l>,
) -> jlong {
    unowned
        .with_env(|env| -> Result<jlong, crate::BridgeError> {
            let socket = socket.try_to_string(env)?;
            let ring_ptr = env.get_direct_buffer_address(&ring)?;
            let ring_len = env.get_direct_buffer_capacity(&ring)?;
            if ring_ptr.is_null() || ring_len < RING_BYTES || !(ring_ptr as usize).is_multiple_of(8)
            {
                return Err(crate::BridgeError(format!(
                    "input ring: need a direct, 8-aligned buffer of {RING_BYTES} bytes"
                )));
            }
            let ring_ref = env.new_global_ref(ring)?;
            let event = ndk::event_fd().ok_or_else(|| crate::BridgeError("eventfd".into()))?;
            let cursor = Arc::new(CursorSlot {
                latest: Mutex::new(None),
                event: File::from(event),
            });
            let mut config = Config::new(socket, (width, height));
            config.scale = scale as f64;
            config.refresh_mhz = (refresh_hz * 1000.0) as i32;
            config.repeat = (repeat_delay_ms.max(1), repeat_rate.max(1));
            let shared = Arc::new(Shared {
                looper: Default::default(),
                completions: Mutex::new(Vec::new()),
            });
            let (tx, rx) = mpsc::channel();
            let (started_tx, started_rx) = mpsc::sync_channel(1);
            let thread_shared = Arc::clone(&shared);
            let thread_cursor = Arc::clone(&cursor);
            let raw_ring = RawRing(ring_ptr);
            let thread = std::thread::Builder::new()
                .name("burrow-compositor".into())
                .spawn(move || {
                    run(
                        config,
                        rx,
                        thread_shared,
                        raw_ring,
                        thread_cursor,
                        started_tx,
                    )
                })
                .map_err(crate::err)?;
            started_rx
                .recv()
                .map_err(crate::err)?
                .map_err(crate::BridgeError)?;
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            DISPLAYS.lock().map_err(crate::err)?.insert(
                id,
                Handle {
                    tx,
                    shared,
                    cursor,
                    thread: Some(thread),
                    _ring: ring_ref,
                },
            );
            Ok(id)
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// `BurrowDisplay.attach(handle, surface): Boolean`: presents on this `Surface` from now on.
// SAFETY: exported with the exact JNI name and signature of `BurrowDisplay.attach`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowDisplay_attach<'l>(
    mut unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: jlong,
    surface: JObject<'l>,
) -> jni::sys::jboolean {
    unowned
        .with_env(|env| -> Result<bool, crate::BridgeError> {
            // SAFETY: `env` is this thread's JNIEnv and `surface` a live Surface argument.
            let window = unsafe { NativeWindow::from_surface(env.get_raw(), surface.as_raw()) }
                .ok_or_else(|| crate::BridgeError("ANativeWindow_fromSurface failed".into()))?;
            let (reply, wait) = mpsc::sync_channel(1);
            with_handle(id, |h| h.send(Cmd::Attach(window, reply)));
            Ok(wait.recv_timeout(Duration::from_secs(2)).unwrap_or(false))
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// `BurrowDisplay.detach(handle)`: the `Surface` is being destroyed; returns once the
/// compositor no longer uses it (call from `surfaceDestroyed`).
// SAFETY: exported with the exact JNI name and signature of `BurrowDisplay.detach`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowDisplay_detach<'l>(
    _unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: jlong,
) {
    let (reply, wait) = mpsc::sync_channel(1);
    if with_handle(id, |h| h.send(Cmd::Detach(reply))).is_some() {
        let _ = wait.recv_timeout(Duration::from_secs(2));
    }
}

/// `BurrowDisplay.resize(handle, width, height, scale)`: new output size (physical pixels).
// SAFETY: exported with the exact JNI name and signature of `BurrowDisplay.resize`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowDisplay_resize<'l>(
    _unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: jlong,
    width: jint,
    height: jint,
    scale: jfloat,
) {
    with_handle(id, |h| h.send(Cmd::Resize(width, height, scale as f64)));
}

/// `BurrowDisplay.stop(handle)`: stops the compositor (clients lose their connection).
// SAFETY: exported with the exact JNI name and signature of `BurrowDisplay.stop`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowDisplay_stop<'l>(
    _unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: jlong,
) {
    let handle = DISPLAYS.lock().ok().and_then(|mut d| d.remove(&id));
    if let Some(mut h) = handle {
        h.send(Cmd::Stop);
        if let Some(t) = h.thread.take() {
            let _ = t.join();
        }
    }
}

/// `BurrowDisplay.inputReady(handle)`: records were added to the input ring (once per Android
/// input batch, not per event).
// SAFETY: exported with the exact JNI name and signature of `BurrowDisplay.inputReady`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowDisplay_inputReady<'l>(
    _unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: jlong,
) {
    with_handle(id, |h| h.shared.wake());
}

/// `BurrowDisplay.setKeyboardLayout(handle, layout, variant): Boolean`: switches the XKB
/// layout; returns once clients have the new keymap (so the next key uses it).
// SAFETY: exported with the exact JNI name and signature of `BurrowDisplay.setKeyboardLayout`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowDisplay_setKeyboardLayout<'l>(
    mut unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: jlong,
    layout: JString<'l>,
    variant: JString<'l>,
) -> jboolean {
    unowned
        .with_env(|env| -> Result<bool, crate::BridgeError> {
            let layout = layout.try_to_string(env)?;
            let variant = variant.try_to_string(env)?;
            let (reply, wait) = mpsc::sync_channel(1);
            with_handle(id, |h| h.send(Cmd::Layout(layout, variant, reply)));
            Ok(wait.recv_timeout(Duration::from_secs(2)).unwrap_or(false))
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

/// `BurrowDisplay.cursorEventFd(handle): Int`: a duplicate of the eventfd that becomes readable
/// when the cursor changed (the caller owns it), or -1.
// SAFETY: exported with the exact JNI name and signature of `BurrowDisplay.cursorEventFd`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowDisplay_cursorEventFd<'l>(
    _unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: jlong,
) -> jint {
    with_handle(id, |h| h.cursor.event.try_clone().ok())
        .flatten()
        .map_or(-1, |f| OwnedFd::from(f).into_raw_fd())
}

/// `BurrowDisplay.takeCursor(handle, buffer): Int`: moves the newest cursor into `buffer` (a
/// direct ByteBuffer of at least 128 + 512·512·4 bytes) and returns its kind, 0 if none.
// SAFETY: exported with the exact JNI name and signature of `BurrowDisplay.takeCursor`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_burrow_jni_BurrowDisplay_takeCursor<'l>(
    mut unowned: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: jlong,
    buffer: JByteBuffer<'l>,
) -> jint {
    unowned
        .with_env(|env| -> Result<jint, crate::BridgeError> {
            let Some(cursor) = with_handle(id, |h| h.cursor.latest.lock().ok()?.take()).flatten()
            else {
                return Ok(CURSOR_NONE);
            };
            let ptr = env.get_direct_buffer_address(&buffer)?;
            let len = env.get_direct_buffer_capacity(&buffer)?;
            if ptr.is_null() || len < CURSOR_HEADER {
                return Ok(CURSOR_NONE);
            }
            // SAFETY: a direct buffer's memory, `len` bytes, owned by the caller's ByteBuffer
            // which it keeps alive (and does not touch) during this call.
            let out = unsafe { std::slice::from_raw_parts_mut(ptr, len) };
            Ok(encode_cursor(&cursor, out))
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}
