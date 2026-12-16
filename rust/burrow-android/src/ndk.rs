//! Minimal hand-written NDK bindings for the presenter (SPEC §6.6): `ASurfaceControl`,
//! `ASurfaceTransaction`, `AHardwareBuffer`, `AChoreographer`, `ALooper`, `ANativeWindow`.
//! Declarations follow the NDK headers of API 37 (`android/surface_control.h`,
//! `android/hardware_buffer.h`, `android/choreographer.h`, `android/looper.h`,
//! `android/native_window_jni.h`, `android/log.h`, `android/sync.h`,
//! `android/performance_hint.h`, `android/thermal.h`). All of them exist at minSdk 37
//! (ADR-0007).
//!
//! The safe wrappers below own their handles and release them on drop.
#![allow(unsafe_code, non_camel_case_types, non_snake_case, dead_code)]

use std::ffi::{CString, c_char, c_int, c_uint, c_void};
use std::os::fd::{FromRawFd, OwnedFd};
use std::ptr::NonNull;

#[repr(C)]
pub struct ANativeWindow {
    _p: [u8; 0],
}
#[repr(C)]
pub struct ASurfaceControl {
    _p: [u8; 0],
}
#[repr(C)]
pub struct ASurfaceTransaction {
    _p: [u8; 0],
}
#[repr(C)]
pub struct ASurfaceTransactionStats {
    _p: [u8; 0],
}
#[repr(C)]
pub struct AHardwareBuffer {
    _p: [u8; 0],
}
#[repr(C)]
pub struct AChoreographer {
    _p: [u8; 0],
}
#[repr(C)]
pub struct AChoreographerFrameCallbackData {
    _p: [u8; 0],
}
#[repr(C)]
pub struct ALooper {
    _p: [u8; 0],
}
#[repr(C)]
pub struct APerformanceHintManager {
    _p: [u8; 0],
}
#[repr(C)]
pub struct APerformanceHintSession {
    _p: [u8; 0],
}
#[repr(C)]
pub struct AWorkDuration {
    _p: [u8; 0],
}
#[repr(C)]
pub struct AThermalManager {
    _p: [u8; 0],
}

/// `struct sync_file_info` (`linux/sync_file.h`).
#[repr(C)]
pub struct sync_file_info {
    pub name: [c_char; 32],
    pub status: i32,
    pub flags: u32,
    pub num_fences: u32,
    pub pad: u32,
    pub sync_fence_info: u64,
}

/// `struct sync_fence_info` (`linux/sync_file.h`).
#[repr(C)]
pub struct sync_fence_info {
    pub obj_name: [c_char; 32],
    pub driver_name: [c_char; 32],
    pub status: i32,
    pub flags: u32,
    pub timestamp_ns: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ARect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct AHardwareBuffer_Desc {
    pub width: u32,
    pub height: u32,
    pub layers: u32,
    pub format: u32,
    pub usage: u64,
    pub stride: u32,
    pub rfu0: u32,
    pub rfu1: u64,
}

pub const AHARDWAREBUFFER_FORMAT_R8G8B8A8_UNORM: u32 = 1;
pub const AHARDWAREBUFFER_FORMAT_R8G8B8X8_UNORM: u32 = 2;
pub const AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN: u64 = 3 << 4;
pub const AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE: u64 = 1 << 8;
pub const AHARDWAREBUFFER_USAGE_COMPOSER_OVERLAY: u64 = 1 << 11;

pub const ASURFACE_TRANSACTION_VISIBILITY_SHOW: i8 = 1;
pub const ASURFACE_TRANSACTION_VISIBILITY_HIDE: i8 = 0;
pub const ASURFACE_TRANSACTION_TRANSPARENCY_TRANSLUCENT: i8 = 1;
pub const ASURFACE_TRANSACTION_TRANSPARENCY_OPAQUE: i8 = 2;

pub const ADATASPACE_SRGB: c_int = 142671872;
pub const ANATIVEWINDOW_FRAME_RATE_COMPATIBILITY_DEFAULT: i8 = 0;
pub const ANATIVEWINDOW_CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS: i8 = 0;

pub const ALOOPER_PREPARE_ALLOW_NON_CALLBACKS: c_int = 1;
pub const ALOOPER_EVENT_INPUT: c_int = 1;
pub const ALOOPER_POLL_WAKE: c_int = -1;
pub const ALOOPER_POLL_CALLBACK: c_int = -2;
pub const ALOOPER_POLL_TIMEOUT: c_int = -3;
pub const ALOOPER_POLL_ERROR: c_int = -4;

pub const ANDROID_LOG_INFO: c_int = 4;
pub const ANDROID_LOG_WARN: c_int = 5;

pub type ASurfaceTransaction_OnComplete =
    unsafe extern "C" fn(context: *mut c_void, stats: *mut ASurfaceTransactionStats);
pub type AChoreographer_vsyncCallback =
    unsafe extern "C" fn(data: *const AChoreographerFrameCallbackData, user: *mut c_void);

#[link(name = "android")]
unsafe extern "C" {
    pub fn ANativeWindow_fromSurface(
        env: *mut jni::sys::JNIEnv,
        surface: jni::sys::jobject,
    ) -> *mut ANativeWindow;
    pub fn ANativeWindow_release(window: *mut ANativeWindow);

    pub fn ASurfaceControl_createFromWindow(
        parent: *mut ANativeWindow,
        name: *const c_char,
    ) -> *mut ASurfaceControl;
    pub fn ASurfaceControl_create(
        parent: *mut ASurfaceControl,
        name: *const c_char,
    ) -> *mut ASurfaceControl;
    pub fn ASurfaceControl_release(sc: *mut ASurfaceControl);

    pub fn ASurfaceTransaction_create() -> *mut ASurfaceTransaction;
    pub fn ASurfaceTransaction_delete(t: *mut ASurfaceTransaction);
    pub fn ASurfaceTransaction_apply(t: *mut ASurfaceTransaction);
    pub fn ASurfaceTransaction_setOnComplete(
        t: *mut ASurfaceTransaction,
        context: *mut c_void,
        func: ASurfaceTransaction_OnComplete,
    );
    pub fn ASurfaceTransaction_reparent(
        t: *mut ASurfaceTransaction,
        sc: *mut ASurfaceControl,
        new_parent: *mut ASurfaceControl,
    );
    pub fn ASurfaceTransaction_setVisibility(
        t: *mut ASurfaceTransaction,
        sc: *mut ASurfaceControl,
        visibility: i8,
    );
    pub fn ASurfaceTransaction_setZOrder(
        t: *mut ASurfaceTransaction,
        sc: *mut ASurfaceControl,
        z: i32,
    );
    pub fn ASurfaceTransaction_setBuffer(
        t: *mut ASurfaceTransaction,
        sc: *mut ASurfaceControl,
        buffer: *mut AHardwareBuffer,
        acquire_fence_fd: c_int,
    );
    pub fn ASurfaceTransaction_setPosition(
        t: *mut ASurfaceTransaction,
        sc: *mut ASurfaceControl,
        x: i32,
        y: i32,
    );
    pub fn ASurfaceTransaction_setCrop(
        t: *mut ASurfaceTransaction,
        sc: *mut ASurfaceControl,
        crop: *const ARect,
    );
    pub fn ASurfaceTransaction_setScale(
        t: *mut ASurfaceTransaction,
        sc: *mut ASurfaceControl,
        x: f32,
        y: f32,
    );
    pub fn ASurfaceTransaction_setBufferTransparency(
        t: *mut ASurfaceTransaction,
        sc: *mut ASurfaceControl,
        transparency: i8,
    );
    pub fn ASurfaceTransaction_setDamageRegion(
        t: *mut ASurfaceTransaction,
        sc: *mut ASurfaceControl,
        rects: *const ARect,
        count: u32,
    );
    pub fn ASurfaceTransaction_setFrameTimeline(t: *mut ASurfaceTransaction, vsync_id: i64);
    pub fn ASurfaceTransaction_setColor(
        t: *mut ASurfaceTransaction,
        sc: *mut ASurfaceControl,
        r: f32,
        g: f32,
        b: f32,
        alpha: f32,
        dataspace: c_int,
    );
    pub fn ASurfaceTransaction_setFrameRateWithChangeStrategy(
        t: *mut ASurfaceTransaction,
        sc: *mut ASurfaceControl,
        frame_rate: f32,
        compatibility: i8,
        change_strategy: i8,
    );

    pub fn ASurfaceTransactionStats_getLatchTime(stats: *mut ASurfaceTransactionStats) -> i64;
    pub fn ASurfaceTransactionStats_getASurfaceControls(
        stats: *mut ASurfaceTransactionStats,
        out: *mut *mut *mut ASurfaceControl,
        size: *mut usize,
    );
    pub fn ASurfaceTransactionStats_releaseASurfaceControls(scs: *mut *mut ASurfaceControl);
    pub fn ASurfaceTransactionStats_getPresentFenceFd(
        stats: *mut ASurfaceTransactionStats,
    ) -> c_int;
    pub fn ASurfaceTransactionStats_getPreviousReleaseFenceFd(
        stats: *mut ASurfaceTransactionStats,
        sc: *mut ASurfaceControl,
    ) -> c_int;

    pub fn AChoreographer_getInstance() -> *mut AChoreographer;
    pub fn AChoreographer_postVsyncCallback(
        c: *mut AChoreographer,
        callback: AChoreographer_vsyncCallback,
        data: *mut c_void,
    ) -> c_int;
    pub fn AChoreographerFrameCallbackData_getFrameTimeNanos(
        d: *const AChoreographerFrameCallbackData,
    ) -> i64;
    pub fn AChoreographerFrameCallbackData_getPreferredFrameTimelineIndex(
        d: *const AChoreographerFrameCallbackData,
    ) -> usize;
    pub fn AChoreographerFrameCallbackData_getFrameTimelineVsyncId(
        d: *const AChoreographerFrameCallbackData,
        index: usize,
    ) -> i64;
    pub fn AChoreographerFrameCallbackData_getFrameTimelineExpectedPresentationTimeNanos(
        d: *const AChoreographerFrameCallbackData,
        index: usize,
    ) -> i64;

    pub fn ALooper_prepare(opts: c_int) -> *mut ALooper;
    pub fn ALooper_acquire(looper: *mut ALooper);
    pub fn ALooper_release(looper: *mut ALooper);
    pub fn ALooper_wake(looper: *mut ALooper);
    pub fn ALooper_addFd(
        looper: *mut ALooper,
        fd: c_int,
        ident: c_int,
        events: c_int,
        callback: *const c_void,
        data: *mut c_void,
    ) -> c_int;
    pub fn ALooper_removeFd(looper: *mut ALooper, fd: c_int) -> c_int;

    pub fn APerformanceHint_getManager() -> *mut APerformanceHintManager;
    pub fn APerformanceHint_createSession(
        manager: *mut APerformanceHintManager,
        tids: *const i32,
        size: usize,
        target_ns: i64,
    ) -> *mut APerformanceHintSession;
    pub fn APerformanceHint_updateTargetWorkDuration(
        session: *mut APerformanceHintSession,
        target_ns: i64,
    ) -> c_int;
    pub fn APerformanceHint_reportActualWorkDuration2(
        session: *mut APerformanceHintSession,
        work: *mut AWorkDuration,
    ) -> c_int;
    pub fn APerformanceHint_closeSession(session: *mut APerformanceHintSession);
    pub fn AWorkDuration_create() -> *mut AWorkDuration;
    pub fn AWorkDuration_release(work: *mut AWorkDuration);
    pub fn AWorkDuration_setWorkPeriodStartTimestampNanos(work: *mut AWorkDuration, ns: i64);
    pub fn AWorkDuration_setActualTotalDurationNanos(work: *mut AWorkDuration, ns: i64);
    pub fn AWorkDuration_setActualCpuDurationNanos(work: *mut AWorkDuration, ns: i64);
    pub fn AWorkDuration_setActualGpuDurationNanos(work: *mut AWorkDuration, ns: i64);

    pub fn AThermal_acquireManager() -> *mut AThermalManager;
    pub fn AThermal_releaseManager(manager: *mut AThermalManager);
    pub fn AThermal_getThermalHeadroom(manager: *mut AThermalManager, forecast_s: c_int) -> f32;
    pub fn ALooper_pollOnce(
        timeout_ms: c_int,
        out_fd: *mut c_int,
        out_events: *mut c_int,
        out_data: *mut *mut c_void,
    ) -> c_int;
}

#[link(name = "nativewindow")]
unsafe extern "C" {
    pub fn AHardwareBuffer_allocate(
        desc: *const AHardwareBuffer_Desc,
        out: *mut *mut AHardwareBuffer,
    ) -> c_int;
    pub fn AHardwareBuffer_release(buffer: *mut AHardwareBuffer);
    pub fn AHardwareBuffer_describe(buffer: *const AHardwareBuffer, out: *mut AHardwareBuffer_Desc);
    pub fn AHardwareBuffer_lock(
        buffer: *mut AHardwareBuffer,
        usage: u64,
        fence: i32,
        rect: *const ARect,
        out: *mut *mut c_void,
    ) -> c_int;
    pub fn AHardwareBuffer_unlock(buffer: *mut AHardwareBuffer, fence: *mut i32) -> c_int;
}

#[link(name = "sync")]
unsafe extern "C" {
    fn sync_file_info(fd: i32) -> *mut sync_file_info;
    fn sync_file_info_free(info: *mut sync_file_info);
}

#[repr(C)]
struct timespec {
    tv_sec: i64,
    tv_nsec: i64,
}
const CLOCK_MONOTONIC: c_int = 1;

unsafe extern "C" {
    fn eventfd(initval: c_uint, flags: c_int) -> c_int;
    fn gettid() -> i32;
    fn clock_gettime(clock: c_int, ts: *mut timespec) -> c_int;
}

/// Now on `CLOCK_MONOTONIC` in ns: the clock of Choreographer, fences and ADPF.
pub fn monotonic_ns() -> u64 {
    let mut ts = timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `ts` is a valid out-pointer for the call.
    unsafe { clock_gettime(CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

/// The calling thread's kernel id.
pub fn thread_id() -> i32 {
    // SAFETY: plain syscall wrapper.
    unsafe { gettid() }
}

/// A fence's state: signalled (with the time it signalled, `CLOCK_MONOTONIC` ns), still
/// pending, or in error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FenceState {
    Signaled(u64),
    Pending,
    Error,
}

/// Reads a sync fence's state without waiting. A fence with several points signalled when its
/// last point did.
pub fn fence_state(fd: std::os::fd::BorrowedFd<'_>) -> FenceState {
    use std::os::fd::AsRawFd;
    // SAFETY: `fd` is a live fd for the call; the result is freed below.
    let info = unsafe { sync_file_info(fd.as_raw_fd()) };
    if info.is_null() {
        return FenceState::Error;
    }
    // SAFETY: `info` is a valid sync_file_info until freed; its fence array holds
    // `num_fences` entries (the NDK's sync_get_fence_info).
    let state = unsafe {
        let i = &*info;
        if i.status < 0 {
            FenceState::Error
        } else if i.status == 0 {
            FenceState::Pending
        } else {
            let fences = std::slice::from_raw_parts(
                i.sync_fence_info as usize as *const sync_fence_info,
                i.num_fences as usize,
            );
            FenceState::Signaled(fences.iter().map(|f| f.timestamp_ns).max().unwrap_or(0))
        }
    };
    // SAFETY: allocated by sync_file_info above.
    unsafe { sync_file_info_free(info) };
    state
}

/// An ADPF session (SPEC §6.6 Frame pacing) for the threads that do the per-frame work.
pub struct PerformanceHint {
    session: NonNull<APerformanceHintSession>,
    work: NonNull<AWorkDuration>,
}

impl PerformanceHint {
    /// `None` where the device offers no hint sessions.
    pub fn new(tids: &[i32], target_ns: i64) -> Option<Self> {
        // SAFETY: plain getters/constructors; `tids` is valid for the call.
        unsafe {
            let manager = APerformanceHint_getManager();
            if manager.is_null() {
                return None;
            }
            let session = NonNull::new(APerformanceHint_createSession(
                manager,
                tids.as_ptr(),
                tids.len(),
                target_ns,
            ))?;
            let Some(work) = NonNull::new(AWorkDuration_create()) else {
                APerformanceHint_closeSession(session.as_ptr());
                return None;
            };
            Some(Self { session, work })
        }
    }

    pub fn set_target(&self, target_ns: i64) {
        // SAFETY: the session is live.
        unsafe { APerformanceHint_updateTargetWorkDuration(self.session.as_ptr(), target_ns) };
    }

    /// One work period: it started at `start_ns` (`CLOCK_MONOTONIC`) and took `total_ns`, all
    /// of it on the CPU.
    pub fn report(&self, start_ns: i64, total_ns: i64) {
        let w = self.work.as_ptr();
        // SAFETY: both handles are live; the NDK copies the values.
        unsafe {
            AWorkDuration_setWorkPeriodStartTimestampNanos(w, start_ns);
            AWorkDuration_setActualTotalDurationNanos(w, total_ns.max(1));
            AWorkDuration_setActualCpuDurationNanos(w, total_ns.max(1));
            AWorkDuration_setActualGpuDurationNanos(w, 0);
            APerformanceHint_reportActualWorkDuration2(self.session.as_ptr(), w);
        }
    }
}

impl Drop for PerformanceHint {
    fn drop(&mut self) {
        // SAFETY: we own both handles.
        unsafe {
            AWorkDuration_release(self.work.as_ptr());
            APerformanceHint_closeSession(self.session.as_ptr());
        }
    }
}

/// The thermal service, for the headroom that steps the refresh down (SPEC §6.6).
pub struct Thermal(NonNull<AThermalManager>);

impl Thermal {
    pub fn new() -> Option<Self> {
        // SAFETY: plain constructor.
        NonNull::new(unsafe { AThermal_acquireManager() }).map(Self)
    }

    /// Thermal headroom now: 1.0 means severe throttling. `None` if unknown (unsupported, or
    /// asked more often than once a second).
    pub fn headroom(&self) -> Option<f32> {
        // SAFETY: the manager is live.
        let h = unsafe { AThermal_getThermalHeadroom(self.0.as_ptr(), 0) };
        h.is_finite().then_some(h)
    }
}

impl Drop for Thermal {
    fn drop(&mut self) {
        // SAFETY: we own the manager.
        unsafe { AThermal_releaseManager(self.0.as_ptr()) }
    }
}
const EFD_CLOEXEC: c_int = 0o2000000;
const EFD_NONBLOCK: c_int = 0o4000;

/// A non-blocking, close-on-exec eventfd (bionic): a counter another thread or `Looper` can
/// wait on. Written and read as 8-byte native-endian counts.
pub fn event_fd() -> Option<std::os::fd::OwnedFd> {
    use std::os::fd::FromRawFd;
    // SAFETY: plain syscall wrapper; a non-negative result is a new fd we own.
    let fd = unsafe { eventfd(0, EFD_CLOEXEC | EFD_NONBLOCK) };
    // SAFETY: `fd` was just created and is owned by nobody else.
    (fd >= 0).then(|| unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) })
}

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

/// Writes one line to logcat under the tag `Burrow/compositor`.
pub fn log(prio: c_int, msg: &str) {
    let text = CString::new(msg.replace('\0', " ")).unwrap_or_default();
    // SAFETY: both pointers are valid NUL-terminated strings for the duration of the call.
    unsafe { __android_log_write(prio, c"Burrow/compositor".as_ptr(), text.as_ptr()) };
}

/// An `ANativeWindow` reference (from a `Surface`). Released on drop.
pub struct NativeWindow(NonNull<ANativeWindow>);

// SAFETY: ANativeWindow is reference-counted and thread-safe in the platform; we only hand
// the pointer to ASurfaceControl_createFromWindow on the compositor thread.
unsafe impl Send for NativeWindow {}

impl NativeWindow {
    /// # Safety
    /// `env` must be the current thread's valid JNIEnv and `surface` a live `android.view.Surface`.
    pub unsafe fn from_surface(
        env: *mut jni::sys::JNIEnv,
        surface: jni::sys::jobject,
    ) -> Option<Self> {
        // SAFETY: guaranteed by the caller; the returned reference is owned by us.
        NonNull::new(unsafe { ANativeWindow_fromSurface(env, surface) }).map(Self)
    }
}

impl Drop for NativeWindow {
    fn drop(&mut self) {
        // SAFETY: we own one reference, acquired by ANativeWindow_fromSurface.
        unsafe { ANativeWindow_release(self.0.as_ptr()) }
    }
}

/// An `ASurfaceControl` we created. Released on drop (the layer stays on screen until a
/// transaction reparents it to null).
pub struct SurfaceControl(NonNull<ASurfaceControl>);

impl SurfaceControl {
    pub fn from_window(window: &NativeWindow, name: &str) -> Option<Self> {
        let name = CString::new(name).ok()?;
        // SAFETY: the window reference is live (owned by `window`), name is NUL-terminated.
        NonNull::new(unsafe { ASurfaceControl_createFromWindow(window.0.as_ptr(), name.as_ptr()) })
            .map(Self)
    }

    pub fn child(&self, name: &str) -> Option<Self> {
        let name = CString::new(name).ok()?;
        // SAFETY: self is a live surface control; name is NUL-terminated.
        NonNull::new(unsafe { ASurfaceControl_create(self.0.as_ptr(), name.as_ptr()) }).map(Self)
    }

    pub fn as_ptr(&self) -> *mut ASurfaceControl {
        self.0.as_ptr()
    }
}

impl Drop for SurfaceControl {
    fn drop(&mut self) {
        // SAFETY: we own the reference from ASurfaceControl_create*.
        unsafe { ASurfaceControl_release(self.0.as_ptr()) }
    }
}

/// An `AHardwareBuffer` we allocated. Released on drop (the display keeps its own reference
/// while it shows the buffer).
pub struct HardwareBuffer {
    ptr: NonNull<AHardwareBuffer>,
    pub width: u32,
    pub height: u32,
    /// Row pitch in pixels.
    pub stride: u32,
}

impl HardwareBuffer {
    pub fn allocate(width: u32, height: u32, format: u32) -> Option<Self> {
        let desc = AHardwareBuffer_Desc {
            width,
            height,
            layers: 1,
            format,
            usage: AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN
                | AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE
                | AHARDWAREBUFFER_USAGE_COMPOSER_OVERLAY,
            ..Default::default()
        };
        let mut out = std::ptr::null_mut();
        // SAFETY: desc and out are valid for the call.
        if unsafe { AHardwareBuffer_allocate(&desc, &mut out) } != 0 {
            return None;
        }
        let ptr = NonNull::new(out)?;
        let mut actual = AHardwareBuffer_Desc::default();
        // SAFETY: ptr is the buffer just allocated; actual is valid for writing.
        unsafe { AHardwareBuffer_describe(ptr.as_ptr(), &mut actual) };
        Some(Self {
            ptr,
            width,
            height,
            stride: actual.stride,
        })
    }

    pub fn as_ptr(&self) -> *mut AHardwareBuffer {
        self.ptr.as_ptr()
    }

    /// Locks for CPU writing after `fence` signals (the fence is consumed) and calls `f` with
    /// the pixels (`stride × height × 4` bytes). `None` if the lock failed.
    pub fn write<T>(
        &self,
        fence: Option<OwnedFd>,
        region: ARect,
        f: impl FnOnce(&mut [u8]) -> T,
    ) -> Option<(T, WriteTimes)> {
        let t0 = monotonic_ns();
        // Wait for the release fence here rather than in AHardwareBuffer_lock, so the wait
        // and the lock itself are timed apart (same semantics: lock waits on it otherwise).
        if let Some(fence) = fence {
            wait_fence(&fence);
        }
        let t1 = monotonic_ns();
        let mut addr = std::ptr::null_mut();
        // SAFETY: the buffer is live; no fence (waited above); `region` is a valid ARect.
        let r = unsafe {
            AHardwareBuffer_lock(
                self.as_ptr(),
                AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN,
                -1,
                &region,
                &mut addr,
            )
        };
        if r != 0 || addr.is_null() {
            return None;
        }
        let t2 = monotonic_ns();
        let len = self.stride as usize * self.height as usize * 4;
        // SAFETY: while locked, `addr` maps the whole buffer, stride × height pixels of 4 bytes,
        // and nothing else accesses it from the CPU (the buffer is not on screen: its release
        // fence was waited for above).
        let pixels = unsafe { std::slice::from_raw_parts_mut(addr.cast::<u8>(), len) };
        let out = f(pixels);
        let t3 = monotonic_ns();
        // SAFETY: paired with the successful lock above; a null fence makes the unlock
        // synchronous, so the buffer is ready when setBuffer is called with no acquire fence.
        unsafe { AHardwareBuffer_unlock(self.as_ptr(), std::ptr::null_mut()) };
        let t4 = monotonic_ns();
        Some((
            out,
            WriteTimes {
                fence_ns: t1 - t0,
                lock_ns: t2 - t1,
                copy_ns: t3 - t2,
                unlock_ns: t4 - t3,
            },
        ))
    }
}

/// Where the time of one [`HardwareBuffer::write`] went.
#[derive(Clone, Copy, Debug, Default)]
pub struct WriteTimes {
    pub fence_ns: u64,
    pub lock_ns: u64,
    pub copy_ns: u64,
    pub unlock_ns: u64,
}

#[repr(C)]
struct pollfd {
    fd: c_int,
    events: i16,
    revents: i16,
}
const POLLIN: i16 = 1;

unsafe extern "C" {
    fn poll(fds: *mut pollfd, n: u64, timeout_ms: c_int) -> c_int;
}

/// Blocks until a sync fence signals (or errors).
fn wait_fence(fence: &OwnedFd) {
    use std::os::fd::AsRawFd;
    let mut p = pollfd {
        fd: fence.as_raw_fd(),
        events: POLLIN,
        revents: 0,
    };
    // EINTR: poll again. A fence in error also wakes poll.
    // SAFETY: `p` is a valid pollfd for the call; the fd is live.
    while unsafe { poll(&mut p, 1, -1) } < 0
        && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted
    {}
}

impl Drop for HardwareBuffer {
    fn drop(&mut self) {
        // SAFETY: we own the reference from AHardwareBuffer_allocate.
        unsafe { AHardwareBuffer_release(self.ptr.as_ptr()) }
    }
}

// SAFETY: AHardwareBuffer handles are reference-counted and usable from any thread.
unsafe impl Send for HardwareBuffer {}

/// One `ASurfaceTransaction`. Deleted on drop (after `apply`, if it was applied).
pub struct Transaction(NonNull<ASurfaceTransaction>);

impl Transaction {
    pub fn new() -> Option<Self> {
        // SAFETY: plain constructor.
        NonNull::new(unsafe { ASurfaceTransaction_create() }).map(Self)
    }
    fn t(&self) -> *mut ASurfaceTransaction {
        self.0.as_ptr()
    }
    // SAFETY (all setters below): the transaction and the surface control are live for the
    // call; the NDK copies every argument.
    pub fn show(&self, sc: &SurfaceControl) {
        unsafe {
            ASurfaceTransaction_setVisibility(
                self.t(),
                sc.as_ptr(),
                ASURFACE_TRANSACTION_VISIBILITY_SHOW,
            )
        }
    }
    pub fn hide(&self, sc: &SurfaceControl) {
        unsafe {
            ASurfaceTransaction_setVisibility(
                self.t(),
                sc.as_ptr(),
                ASURFACE_TRANSACTION_VISIBILITY_HIDE,
            )
        }
    }
    pub fn remove(&self, sc: &SurfaceControl) {
        unsafe { ASurfaceTransaction_reparent(self.t(), sc.as_ptr(), std::ptr::null_mut()) }
    }
    pub fn z_order(&self, sc: &SurfaceControl, z: i32) {
        unsafe { ASurfaceTransaction_setZOrder(self.t(), sc.as_ptr(), z) }
    }
    pub fn buffer(&self, sc: &SurfaceControl, buffer: &HardwareBuffer) {
        unsafe { ASurfaceTransaction_setBuffer(self.t(), sc.as_ptr(), buffer.as_ptr(), -1) }
    }
    pub fn position(&self, sc: &SurfaceControl, x: i32, y: i32) {
        unsafe { ASurfaceTransaction_setPosition(self.t(), sc.as_ptr(), x, y) }
    }
    pub fn crop(&self, sc: &SurfaceControl, crop: ARect) {
        unsafe { ASurfaceTransaction_setCrop(self.t(), sc.as_ptr(), &crop) }
    }
    pub fn scale(&self, sc: &SurfaceControl, x: f32, y: f32) {
        unsafe { ASurfaceTransaction_setScale(self.t(), sc.as_ptr(), x, y) }
    }
    pub fn opaque(&self, sc: &SurfaceControl, opaque: bool) {
        let v = if opaque {
            ASURFACE_TRANSACTION_TRANSPARENCY_OPAQUE
        } else {
            ASURFACE_TRANSACTION_TRANSPARENCY_TRANSLUCENT
        };
        unsafe { ASurfaceTransaction_setBufferTransparency(self.t(), sc.as_ptr(), v) }
    }
    pub fn damage(&self, sc: &SurfaceControl, rects: &[ARect]) {
        unsafe {
            ASurfaceTransaction_setDamageRegion(
                self.t(),
                sc.as_ptr(),
                rects.as_ptr(),
                rects.len() as u32,
            )
        }
    }
    /// A buffer-less layer filled with this (straight, not premultiplied) sRGB colour over its
    /// crop: the composer draws it, nothing is copied.
    pub fn color(&self, sc: &SurfaceControl, rgba: [f32; 4]) {
        let [r, g, b, a] = rgba;
        unsafe { ASurfaceTransaction_setColor(self.t(), sc.as_ptr(), r, g, b, a, ADATASPACE_SRGB) }
    }
    pub fn frame_timeline(&self, vsync_id: i64) {
        unsafe { ASurfaceTransaction_setFrameTimeline(self.t(), vsync_id) }
    }
    /// The layer's content rate in Hz (0 = no preference); the display switches only where
    /// that is seamless.
    pub fn frame_rate(&self, sc: &SurfaceControl, hz: f32) {
        unsafe {
            ASurfaceTransaction_setFrameRateWithChangeStrategy(
                self.t(),
                sc.as_ptr(),
                hz,
                ANATIVEWINDOW_FRAME_RATE_COMPATIBILITY_DEFAULT,
                ANATIVEWINDOW_CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS,
            )
        }
    }
    /// # Safety
    /// `func` must accept `context` and free it exactly once.
    pub unsafe fn on_complete(&self, context: *mut c_void, func: ASurfaceTransaction_OnComplete) {
        unsafe { ASurfaceTransaction_setOnComplete(self.t(), context, func) }
    }
    pub fn apply(&self) {
        unsafe { ASurfaceTransaction_apply(self.t()) }
    }
}

impl Drop for Transaction {
    fn drop(&mut self) {
        // SAFETY: we own the transaction.
        unsafe { ASurfaceTransaction_delete(self.0.as_ptr()) }
    }
}

/// The present fence of a completed transaction (`None` where the device has none).
///
/// # Safety
/// `stats` must be the pointer passed to an OnComplete callback, used during that callback.
pub unsafe fn present_fence(stats: *mut ASurfaceTransactionStats) -> Option<OwnedFd> {
    // SAFETY: stats is valid during the callback (caller); we own the returned fd.
    let fd = unsafe { ASurfaceTransactionStats_getPresentFenceFd(stats) };
    // SAFETY: a non-negative fd is ours to close.
    (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Reads the per-surface release fences of a completed transaction.
///
/// # Safety
/// `stats` must be the pointer passed to an OnComplete callback, used during that callback.
pub unsafe fn release_fences(
    stats: *mut ASurfaceTransactionStats,
) -> Vec<(usize, Option<OwnedFd>)> {
    let mut list = std::ptr::null_mut();
    let mut n = 0usize;
    let mut out = Vec::new();
    // SAFETY: stats is valid during the callback (caller); the list is released below.
    unsafe {
        ASurfaceTransactionStats_getASurfaceControls(stats, &mut list, &mut n);
        if list.is_null() {
            return out;
        }
        for i in 0..n {
            let sc = *list.add(i);
            let fd = ASurfaceTransactionStats_getPreviousReleaseFenceFd(stats, sc);
            // The caller owns the returned fence fd.
            out.push((sc as usize, (fd >= 0).then(|| OwnedFd::from_raw_fd(fd))));
        }
        ASurfaceTransactionStats_releaseASurfaceControls(list);
    }
    out
}
