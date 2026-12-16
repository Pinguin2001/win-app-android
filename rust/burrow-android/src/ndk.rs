//! Minimal hand-written NDK bindings for the presenter (SPEC §6.6): `ASurfaceControl`,
//! `ASurfaceTransaction`, `AHardwareBuffer`, `AChoreographer`, `ALooper`, `ANativeWindow`.
//! Declarations follow the NDK headers of API 37 (`android/surface_control.h`,
//! `android/hardware_buffer.h`, `android/choreographer.h`, `android/looper.h`,
//! `android/native_window_jni.h`, `android/log.h`). All of them exist at minSdk 37 (ADR-0007).
//!
//! The safe wrappers below own their handles and release them on drop.
#![allow(unsafe_code, non_camel_case_types, non_snake_case, dead_code)]

use std::ffi::{CString, c_char, c_int, c_uint, c_void};
use std::os::fd::{FromRawFd, IntoRawFd, OwnedFd};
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

    pub fn ASurfaceTransactionStats_getLatchTime(stats: *mut ASurfaceTransactionStats) -> i64;
    pub fn ASurfaceTransactionStats_getASurfaceControls(
        stats: *mut ASurfaceTransactionStats,
        out: *mut *mut *mut ASurfaceControl,
        size: *mut usize,
    );
    pub fn ASurfaceTransactionStats_releaseASurfaceControls(scs: *mut *mut ASurfaceControl);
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

unsafe extern "C" {
    fn eventfd(initval: c_uint, flags: c_int) -> c_int;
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
    ) -> Option<T> {
        let fence_fd = fence.map_or(-1, IntoRawFd::into_raw_fd);
        let mut addr = std::ptr::null_mut();
        // SAFETY: the buffer is live; AHardwareBuffer_lock waits for and takes ownership of the
        // fence; `region` is a valid ARect.
        let r = unsafe {
            AHardwareBuffer_lock(
                self.as_ptr(),
                AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN,
                fence_fd,
                &region,
                &mut addr,
            )
        };
        if r != 0 || addr.is_null() {
            return None;
        }
        let len = self.stride as usize * self.height as usize * 4;
        // SAFETY: while locked, `addr` maps the whole buffer, stride × height pixels of 4 bytes,
        // and nothing else accesses it from the CPU (the buffer is not on screen: its release
        // fence was waited for above).
        let pixels = unsafe { std::slice::from_raw_parts_mut(addr.cast::<u8>(), len) };
        let out = f(pixels);
        // SAFETY: paired with the successful lock above; a null fence makes the unlock
        // synchronous, so the buffer is ready when setBuffer is called with no acquire fence.
        unsafe { AHardwareBuffer_unlock(self.as_ptr(), std::ptr::null_mut()) };
        Some(out)
    }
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
    pub fn frame_timeline(&self, vsync_id: i64) {
        unsafe { ASurfaceTransaction_setFrameTimeline(self.t(), vsync_id) }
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
