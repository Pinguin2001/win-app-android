//! EGL + GLES2 through `dlopen` (libEGL.so.1, libGLESv2.so.2 from the image's Mesa): the
//! guest binary has no build-time GL dependency. Only what the probe needs.
#![allow(unsafe_code, non_snake_case)]

use std::ffi::{CStr, CString, c_char, c_void};

pub type EGLDisplay = *mut c_void;
pub type EGLContext = *mut c_void;
pub type EGLImage = *mut c_void;
pub type EGLint = i32;
pub type GLuint = u32;
pub type GLenum = u32;

pub const EGL_PLATFORM_SURFACELESS_MESA: u32 = 0x31DD;
pub const EGL_EXTENSIONS: EGLint = 0x3055;
pub const EGL_VENDOR: EGLint = 0x3053;
pub const EGL_OPENGL_ES_API: u32 = 0x30A0;
pub const EGL_CONTEXT_CLIENT_VERSION: EGLint = 0x3098;
pub const EGL_NONE: EGLint = 0x3038;
pub const EGL_LINUX_DMA_BUF_EXT: u32 = 0x3270;
pub const EGL_WIDTH: EGLint = 0x3057;
pub const EGL_HEIGHT: EGLint = 0x3056;
pub const EGL_LINUX_DRM_FOURCC_EXT: EGLint = 0x3271;
pub const EGL_DMA_BUF_PLANE0_FD_EXT: EGLint = 0x3272;
pub const EGL_DMA_BUF_PLANE0_OFFSET_EXT: EGLint = 0x3273;
pub const EGL_DMA_BUF_PLANE0_PITCH_EXT: EGLint = 0x3274;
pub const EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT: EGLint = 0x3443;
pub const EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT: EGLint = 0x3444;
pub const EGL_IMAGE_PRESERVED_KHR: EGLint = 0x30D2;

pub const GL_TEXTURE_2D: GLenum = 0x0DE1;
pub const GL_TEXTURE_MIN_FILTER: GLenum = 0x2801;
pub const GL_TEXTURE_MAG_FILTER: GLenum = 0x2800;
pub const GL_NEAREST: i32 = 0x2600;
pub const GL_FRAMEBUFFER: GLenum = 0x8D40;
pub const GL_COLOR_ATTACHMENT0: GLenum = 0x8CE0;
pub const GL_FRAMEBUFFER_COMPLETE: GLenum = 0x8CD5;
pub const GL_RGBA: GLenum = 0x1908;
pub const GL_UNSIGNED_BYTE: GLenum = 0x1401;
pub const GL_COLOR_BUFFER_BIT: u32 = 0x4000;
pub const GL_RENDERER: GLenum = 0x1F01;
pub const GL_VERSION: GLenum = 0x1F02;

/// The entry points, resolved once. Function pointers stay valid while the libraries are
/// loaded, which is for the life of the process (they are never closed).
pub struct Api {
    pub eglGetPlatformDisplayEXT:
        unsafe extern "C" fn(u32, *mut c_void, *const EGLint) -> EGLDisplay,
    pub eglInitialize: unsafe extern "C" fn(EGLDisplay, *mut EGLint, *mut EGLint) -> u32,
    pub eglQueryString: unsafe extern "C" fn(EGLDisplay, EGLint) -> *const c_char,
    pub eglBindAPI: unsafe extern "C" fn(u32) -> u32,
    pub eglCreateContext:
        unsafe extern "C" fn(EGLDisplay, *mut c_void, EGLContext, *const EGLint) -> EGLContext,
    pub eglMakeCurrent:
        unsafe extern "C" fn(EGLDisplay, *mut c_void, *mut c_void, EGLContext) -> u32,
    pub eglGetError: unsafe extern "C" fn() -> EGLint,
    pub eglCreateImageKHR:
        unsafe extern "C" fn(EGLDisplay, EGLContext, u32, *mut c_void, *const EGLint) -> EGLImage,
    pub glEGLImageTargetTexture2DOES: unsafe extern "C" fn(GLenum, EGLImage),
    pub glGetString: unsafe extern "C" fn(GLenum) -> *const u8,
    pub glGenTextures: unsafe extern "C" fn(i32, *mut GLuint),
    pub glBindTexture: unsafe extern "C" fn(GLenum, GLuint),
    pub glTexParameteri: unsafe extern "C" fn(GLenum, GLenum, i32),
    pub glGenFramebuffers: unsafe extern "C" fn(i32, *mut GLuint),
    pub glBindFramebuffer: unsafe extern "C" fn(GLenum, GLuint),
    pub glFramebufferTexture2D: unsafe extern "C" fn(GLenum, GLenum, GLenum, GLuint, i32),
    pub glCheckFramebufferStatus: unsafe extern "C" fn(GLenum) -> GLenum,
    pub glViewport: unsafe extern "C" fn(i32, i32, i32, i32),
    pub glClearColor: unsafe extern "C" fn(f32, f32, f32, f32),
    pub glClear: unsafe extern "C" fn(u32),
    pub glReadPixels: unsafe extern "C" fn(i32, i32, i32, i32, GLenum, GLenum, *mut c_void),
    pub glFinish: unsafe extern "C" fn(),
    pub glGetError: unsafe extern "C" fn() -> GLenum,
}

/// A resolved symbol as the function pointer type `F`.
///
/// # Safety
/// `F` must be the `unsafe extern "C" fn` type of the C function `p` points to.
unsafe fn cast<F: Copy>(p: *mut c_void) -> F {
    assert_eq!(std::mem::size_of::<F>(), std::mem::size_of::<*mut c_void>());
    // SAFETY: same size (checked), and the caller vouches that `F` matches the function.
    unsafe { std::mem::transmute_copy(&p) }
}

fn open(name: &str) -> Result<*mut c_void, String> {
    let c = CString::new(name).unwrap();
    // SAFETY: dlopen with a valid NUL-terminated name; the handle is never closed.
    let h = unsafe { libc::dlopen(c.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) };
    if h.is_null() {
        Err(format!("cannot load {name}"))
    } else {
        Ok(h)
    }
}

impl Api {
    pub fn load() -> Result<Api, String> {
        let egl = open("libEGL.so.1")?;
        let gles = open("libGLESv2.so.2")?;
        let sym = |h: *mut c_void, n: &str| -> Result<*mut c_void, String> {
            let c = CString::new(n).unwrap();
            // SAFETY: dlsym on a live handle with a valid name.
            let p = unsafe { libc::dlsym(h, c.as_ptr()) };
            if p.is_null() {
                Err(format!("{n} not found"))
            } else {
                Ok(p)
            }
        };
        let get_proc = sym(egl, "eglGetProcAddress")?;
        // SAFETY: eglGetProcAddress has this C signature (EGL 1.4).
        let get_proc: unsafe extern "C" fn(*const c_char) -> *mut c_void =
            unsafe { std::mem::transmute(get_proc) };
        let ext = |n: &str| -> Result<*mut c_void, String> {
            let c = CString::new(n).unwrap();
            // SAFETY: eglGetProcAddress with a valid name; null means unsupported.
            let p = unsafe { get_proc(c.as_ptr()) };
            if p.is_null() {
                Err(format!("{n} not available"))
            } else {
                Ok(p)
            }
        };
        // SAFETY: each pointer was resolved by name for the entry point whose C signature the
        // field declares (Khronos EGL 1.4/1.5 and GLES 2.0 headers, EGL_KHR_image_base,
        // EGL_EXT_platform_base, GL_OES_EGL_image).
        unsafe {
            Ok(Api {
                eglGetPlatformDisplayEXT: cast(ext("eglGetPlatformDisplayEXT")?),
                eglInitialize: cast(sym(egl, "eglInitialize")?),
                eglQueryString: cast(sym(egl, "eglQueryString")?),
                eglBindAPI: cast(sym(egl, "eglBindAPI")?),
                eglCreateContext: cast(sym(egl, "eglCreateContext")?),
                eglMakeCurrent: cast(sym(egl, "eglMakeCurrent")?),
                eglGetError: cast(sym(egl, "eglGetError")?),
                eglCreateImageKHR: cast(ext("eglCreateImageKHR")?),
                glEGLImageTargetTexture2DOES: cast(ext("glEGLImageTargetTexture2DOES")?),
                glGetString: cast(sym(gles, "glGetString")?),
                glGenTextures: cast(sym(gles, "glGenTextures")?),
                glBindTexture: cast(sym(gles, "glBindTexture")?),
                glTexParameteri: cast(sym(gles, "glTexParameteri")?),
                glGenFramebuffers: cast(sym(gles, "glGenFramebuffers")?),
                glBindFramebuffer: cast(sym(gles, "glBindFramebuffer")?),
                glFramebufferTexture2D: cast(sym(gles, "glFramebufferTexture2D")?),
                glCheckFramebufferStatus: cast(sym(gles, "glCheckFramebufferStatus")?),
                glViewport: cast(sym(gles, "glViewport")?),
                glClearColor: cast(sym(gles, "glClearColor")?),
                glClear: cast(sym(gles, "glClear")?),
                glReadPixels: cast(sym(gles, "glReadPixels")?),
                glFinish: cast(sym(gles, "glFinish")?),
                glGetError: cast(sym(gles, "glGetError")?),
            })
        }
    }
}

/// A C string from EGL/GL, or "" for null.
pub fn text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: EGL and GL return NUL-terminated static strings.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

use burrow_proto::hwbuffer::{
    Answer, DRAW_RGBA, DRM_FORMAT_MOD_INVALID, Offer, Status, pattern, sample_points,
};
use std::os::fd::RawFd;
use std::time::Instant;

/// Imports the host buffer `fd` described by `o` as an EGLImage on a surfaceless display,
/// reads the host's pattern back through the GPU, then clears the buffer to [`DRAW_RGBA`].
/// Progress goes to `log` (the guest's stderr).
pub fn probe(o: &Offer, fd: RawFd, log: &mut dyn FnMut(String)) -> Answer {
    let fail = |status| Answer {
        status,
        matched: 0,
        drawn_rgba: [0; 4],
        gpu_micros: 0,
    };
    let api = match Api::load() {
        Ok(a) => a,
        Err(e) => {
            log(format!("EGL/GLES: {e}"));
            return fail(Status::NoEgl);
        }
    };
    let none = std::ptr::null_mut();
    // SAFETY: every call below follows the EGL/GLES contracts: the display is initialised
    // before use, a context is current before any GL call, all attribute lists end with
    // EGL_NONE, and the read buffer holds the 4 bytes one RGBA pixel needs.
    unsafe {
        let dpy =
            (api.eglGetPlatformDisplayEXT)(EGL_PLATFORM_SURFACELESS_MESA, none, std::ptr::null());
        let (mut major, mut minor) = (0, 0);
        if dpy.is_null() || (api.eglInitialize)(dpy, &mut major, &mut minor) == 0 {
            log(format!(
                "EGL: no surfaceless display (error 0x{:x})",
                (api.eglGetError)()
            ));
            return fail(Status::NoEgl);
        }
        let exts = text((api.eglQueryString)(dpy, EGL_EXTENSIONS));
        let has = |e: &str| exts.split_whitespace().any(|x| x == e);
        log(format!(
            "EGL {major}.{minor} {}; dma_buf_import {}, modifiers {}, surfaceless_context {}",
            text((api.eglQueryString)(dpy, EGL_VENDOR)),
            has("EGL_EXT_image_dma_buf_import"),
            has("EGL_EXT_image_dma_buf_import_modifiers"),
            has("EGL_KHR_surfaceless_context"),
        ));
        if !has("EGL_EXT_image_dma_buf_import") {
            return fail(Status::NoEgl);
        }
        (api.eglBindAPI)(EGL_OPENGL_ES_API);
        let ctx_attr = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
        let ctx = (api.eglCreateContext)(dpy, none, none, ctx_attr.as_ptr());
        if ctx.is_null() || (api.eglMakeCurrent)(dpy, none, none, ctx) == 0 {
            log(format!(
                "EGL: no GLES context without a surface (error 0x{:x})",
                (api.eglGetError)()
            ));
            return fail(Status::NoEgl);
        }
        log(format!(
            "GL: {} / {}",
            text((api.glGetString)(GL_RENDERER).cast()),
            text((api.glGetString)(GL_VERSION).cast())
        ));

        let mut attr = vec![
            EGL_WIDTH,
            o.width as EGLint,
            EGL_HEIGHT,
            o.height as EGLint,
            EGL_LINUX_DRM_FOURCC_EXT,
            o.fourcc as EGLint,
            EGL_DMA_BUF_PLANE0_FD_EXT,
            fd,
            EGL_DMA_BUF_PLANE0_OFFSET_EXT,
            o.offset as EGLint,
            EGL_DMA_BUF_PLANE0_PITCH_EXT,
            o.stride as EGLint,
            EGL_IMAGE_PRESERVED_KHR,
            1,
        ];
        if o.modifier != DRM_FORMAT_MOD_INVALID && has("EGL_EXT_image_dma_buf_import_modifiers") {
            attr.extend([
                EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT,
                o.modifier as u32 as EGLint,
                EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT,
                (o.modifier >> 32) as u32 as EGLint,
            ]);
        }
        attr.push(EGL_NONE);
        let t0 = Instant::now();
        let image = (api.eglCreateImageKHR)(dpy, none, EGL_LINUX_DMA_BUF_EXT, none, attr.as_ptr());
        if image.is_null() {
            log(format!(
                "EGLImage import failed (error 0x{:x})",
                (api.eglGetError)()
            ));
            return fail(Status::ImportFailed);
        }
        let mut tex = 0;
        (api.glGenTextures)(1, &mut tex);
        (api.glBindTexture)(GL_TEXTURE_2D, tex);
        (api.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
        (api.glTexParameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
        (api.glEGLImageTargetTexture2DOES)(GL_TEXTURE_2D, image);
        let mut fbo = 0;
        (api.glGenFramebuffers)(1, &mut fbo);
        (api.glBindFramebuffer)(GL_FRAMEBUFFER, fbo);
        (api.glFramebufferTexture2D)(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        let status = (api.glCheckFramebufferStatus)(GL_FRAMEBUFFER);
        log(format!(
            "imported in {} µs; framebuffer status 0x{status:x}, GL error 0x{:x}",
            t0.elapsed().as_micros(),
            (api.glGetError)()
        ));
        if status != GL_FRAMEBUFFER_COMPLETE {
            return fail(Status::NotRenderable);
        }
        let read = |x: u32, y: u32| {
            let mut px = [0u8; 4];
            (api.glReadPixels)(
                x as i32,
                y as i32,
                1,
                1,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                px.as_mut_ptr().cast(),
            );
            px
        };
        let mut matched = 0;
        for (x, y) in sample_points(o.width, o.height) {
            let (want, got) = (pattern(o.seed, x, y), read(x, y));
            if want == got {
                matched += 1;
            } else if matched < 3 {
                log(format!(
                    "pattern ({x},{y}): host wrote {want:02x?}, GPU reads {got:02x?}"
                ));
            }
        }
        let t1 = Instant::now();
        (api.glViewport)(0, 0, o.width as i32, o.height as i32);
        let c = |i: usize| DRAW_RGBA[i] as f32 / 255.0;
        (api.glClearColor)(c(0), c(1), c(2), c(3));
        (api.glClear)(GL_COLOR_BUFFER_BIT);
        (api.glFinish)();
        let gpu_micros = t1.elapsed().as_micros().min(u32::MAX as u128) as u32;
        let drawn_rgba = read(o.width / 2, o.height / 2);
        log(format!(
            "pattern {matched} of {} match; cleared in {gpu_micros} µs, reads back {drawn_rgba:02x?}",
            sample_points(o.width, o.height).len()
        ));
        Answer {
            status: Status::Drawn,
            matched,
            drawn_rgba,
            gpu_micros,
        }
    }
}
