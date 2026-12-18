//! `burrow-bench ahb-share --socket PATH [--size WxH] [--timeout S]`: the host half of
//! SPIKE-8 Stage B step 2 (the guest half is `burrow-gpu-probe`).
//!
//! 1. Allocate a linear RGBA8 graphics buffer and write a test pattern into it with the CPU.
//!    Android: an `AHardwareBuffer` with GPU render/sample + composer usage; its dmabuf fd comes
//!    from `AHardwareBuffer_sendHandleToUnixSocket` over a socketpair (the NDK has no public
//!    `getNativeHandle`), whose `SCM_RIGHTS` message carries the native handle's fds.
//!    Desktop: an unlinked file stands in, which llvmpipe can map (no GPU involved).
//! 2. Listen on PATH, hand the buffer to the guest (an [`Offer`] + the fd), wait for its
//!    [`Answer`].
//! 3. Read the buffer back with the CPU: the guest's colour must be there.
//!
//! One JSON line with the result. Exit 0 only if the guest read the pattern and its drawing
//! reached the host's buffer.

use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixListener;
use std::time::{Duration, Instant};

use burrow_proto::hwbuffer::{
    Answer, DRAW_RGBA, DRM_FORMAT_ABGR8888, DRM_FORMAT_MOD_LINEAR, Offer, PATTERN_SAMPLES, Status,
    pattern, sample_points,
};

#[path = "../../burrow-gpuprobe/src/fdpass.rs"]
mod fdpass;

pub struct Args {
    pub socket: String,
    pub width: u32,
    pub height: u32,
    pub timeout: Duration,
}

pub fn parse(mut it: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut a = Args {
        socket: String::new(),
        width: 1280,
        height: 800,
        timeout: Duration::from_secs(60),
    };
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--socket" => a.socket = value()?,
            "--size" => {
                let v = value()?;
                let (w, h) = v
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                    .ok_or_else(|| format!("--size {v}: expected WxH"))?;
                (a.width, a.height) = (w, h);
            }
            "--timeout" => {
                a.timeout =
                    Duration::from_secs(value()?.parse().map_err(|e| format!("--timeout: {e}"))?)
            }
            _ => {
                return Err(
                    "usage: burrow-bench ahb-share --socket PATH [--size WxH] [--timeout S]".into(),
                );
            }
        }
    }
    if a.socket.is_empty() {
        return Err("--socket is required".into());
    }
    Ok(a)
}

/// A CPU-visible RGBA8 buffer with a dmabuf (or stand-in) fd.
trait Shared {
    fn stride(&self) -> u32;
    fn fd(&self) -> std::os::fd::RawFd;
    fn write_rows(&mut self, f: &mut dyn FnMut(u32, &mut [u8])) -> Result<(), String>;
    fn read_pixel(&mut self, x: u32, y: u32) -> Result<[u8; 4], String>;
    fn describe(&self) -> String;
}

pub fn run(a: &Args) -> Result<bool, String> {
    let seed = std::process::id() ^ 0x5eed;
    let t0 = Instant::now();
    #[cfg(target_os = "android")]
    let mut buf: Box<dyn Shared> = Box::new(android::Ahb::allocate(a.width, a.height)?);
    #[cfg(not(target_os = "android"))]
    let mut buf: Box<dyn Shared> = Box::new(desktop::FileBuffer::allocate(a.width, a.height)?);
    let alloc_ms = t0.elapsed().as_secs_f64() * 1e3;
    buf.write_rows(&mut |y, row| {
        for (x, px) in row.chunks_exact_mut(4).enumerate() {
            px.copy_from_slice(&pattern(seed, x as u32, y));
        }
    })?;
    eprintln!(
        "ahb-share: {} ({:.1} ms), waiting on {}",
        buf.describe(),
        alloc_ms,
        a.socket
    );

    let _ = std::fs::remove_file(&a.socket);
    let listener = UnixListener::bind(&a.socket).map_err(|e| format!("bind {}: {e}", a.socket))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + a.timeout;
    let conn = loop {
        match listener.accept() {
            Ok((c, _)) => break c,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20))
            }
            Err(e) => return Err(format!("no guest connected within {:?}: {e}", a.timeout)),
        }
    };
    let _ = std::fs::remove_file(&a.socket);
    conn.set_nonblocking(false).map_err(|e| e.to_string())?;
    conn.set_read_timeout(Some(a.timeout))
        .map_err(|e| e.to_string())?;
    let offer = Offer {
        width: a.width,
        height: a.height,
        stride: buf.stride(),
        fourcc: DRM_FORMAT_ABGR8888,
        offset: 0,
        modifier: DRM_FORMAT_MOD_LINEAR,
        seed,
    };
    let t1 = Instant::now();
    fdpass::send(&conn, &offer.encode(), &[buf.fd()]).map_err(|e| format!("offer: {e}"))?;
    let mut ab = [0u8; Answer::LEN];
    let (n, _) = fdpass::recv(&conn, &mut ab).map_err(|e| format!("answer: {e}"))?;
    let answer = Answer::decode(&ab[..n])?;
    let round_ms = t1.elapsed().as_secs_f64() * 1e3;

    let mut seen = 0;
    if answer.status == Status::Drawn {
        for (x, y) in sample_points(a.width, a.height) {
            if buf.read_pixel(x, y)? == DRAW_RGBA {
                seen += 1;
            }
        }
    }
    let ok = answer.status == Status::Drawn
        && answer.matched == PATTERN_SAMPLES
        && seen == PATTERN_SAMPLES;
    let line = format!(
        "{{\"case\":\"ahb-share\",\"ok\":{ok},\"buffer\":\"{}\",\"width\":{},\"height\":{},\"stride\":{},\"guest\":\"{:?}\",\"patternMatched\":{},\"guestDrew\":\"{:02x?}\",\"hostSees\":{seen},\"samples\":{PATTERN_SAMPLES},\"gpuClearUs\":{},\"roundTripMs\":{round_ms:.1}}}",
        buf.describe().replace('"', "'"),
        a.width,
        a.height,
        buf.stride(),
        answer.status,
        answer.matched,
        answer.drawn_rgba,
        answer.gpu_micros,
    );
    let mut out = std::io::stdout().lock();
    writeln!(out, "{line}").map_err(|e| e.to_string())?;
    let _ = conn.as_raw_fd();
    Ok(ok)
}

#[cfg(not(target_os = "android"))]
mod desktop {
    //! An unlinked file as the buffer: llvmpipe maps the fd it imports, so the whole
    //! import / read / draw round trip runs on desktop Linux without a GPU.

    use std::fs::{File, OpenOptions};
    use std::io::{Read, Seek, SeekFrom, Write};
    use std::os::fd::{AsRawFd, RawFd};

    pub struct FileBuffer {
        file: File,
        width: u32,
        height: u32,
    }

    impl FileBuffer {
        pub fn allocate(width: u32, height: u32) -> Result<Self, String> {
            let path =
                std::env::temp_dir().join(format!("burrow-ahb-share-{}", std::process::id()));
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(&path)
                .map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(&path);
            file.set_len(width as u64 * height as u64 * 4)
                .map_err(|e| e.to_string())?;
            Ok(FileBuffer {
                file,
                width,
                height,
            })
        }
    }

    impl super::Shared for FileBuffer {
        fn stride(&self) -> u32 {
            self.width * 4
        }
        fn fd(&self) -> RawFd {
            self.file.as_raw_fd()
        }
        fn write_rows(&mut self, f: &mut dyn FnMut(u32, &mut [u8])) -> Result<(), String> {
            let mut row = vec![0u8; self.width as usize * 4];
            self.file
                .seek(SeekFrom::Start(0))
                .map_err(|e| e.to_string())?;
            for y in 0..self.height {
                f(y, &mut row);
                self.file.write_all(&row).map_err(|e| e.to_string())?;
            }
            self.file.flush().map_err(|e| e.to_string())
        }
        fn read_pixel(&mut self, x: u32, y: u32) -> Result<[u8; 4], String> {
            let mut px = [0u8; 4];
            let at = (y as u64 * self.width as u64 + x as u64) * 4;
            self.file
                .seek(SeekFrom::Start(at))
                .map_err(|e| e.to_string())?;
            self.file.read_exact(&mut px).map_err(|e| e.to_string())?;
            Ok(px)
        }
        fn describe(&self) -> String {
            format!("file stand-in {}x{}, linear", self.width, self.height)
        }
    }
}

#[cfg(target_os = "android")]
#[allow(unsafe_code, non_camel_case_types)]
mod android {
    //! `AHardwareBuffer` FFI (`android/hardware_buffer.h`) for the share spike.

    use std::ffi::{c_int, c_void};
    use std::os::fd::{AsRawFd, OwnedFd, RawFd};
    use std::os::unix::net::UnixStream;

    use super::fdpass;

    #[repr(C)]
    struct AHardwareBuffer {
        _p: [u8; 0],
    }

    #[repr(C)]
    #[derive(Default)]
    struct AHardwareBuffer_Desc {
        width: u32,
        height: u32,
        layers: u32,
        format: u32,
        usage: u64,
        stride: u32,
        rfu0: u32,
        rfu1: u64,
    }

    #[link(name = "nativewindow")]
    unsafe extern "C" {
        fn AHardwareBuffer_allocate(
            desc: *const AHardwareBuffer_Desc,
            out: *mut *mut AHardwareBuffer,
        ) -> c_int;
        fn AHardwareBuffer_release(buffer: *mut AHardwareBuffer);
        fn AHardwareBuffer_describe(buffer: *const AHardwareBuffer, out: *mut AHardwareBuffer_Desc);
        fn AHardwareBuffer_lock(
            buffer: *mut AHardwareBuffer,
            usage: u64,
            fence: i32,
            rect: *const c_void,
            out: *mut *mut c_void,
        ) -> c_int;
        fn AHardwareBuffer_unlock(buffer: *mut AHardwareBuffer, fence: *mut i32) -> c_int;
        fn AHardwareBuffer_sendHandleToUnixSocket(
            buffer: *const AHardwareBuffer,
            socket_fd: c_int,
        ) -> c_int;
    }

    const FORMAT_RGBA8888: u32 = 1;
    const CPU_READ_RARELY: u64 = 2;
    const CPU_WRITE_RARELY: u64 = 2 << 4;
    const GPU_SAMPLED_IMAGE: u64 = 1 << 8;
    const GPU_COLOR_OUTPUT: u64 = 1 << 9;
    const COMPOSER_OVERLAY: u64 = 1 << 11;
    /// What KWin's output buffer will need (render into it, show it), plus rare CPU access for
    /// the check (which also keeps Qualcomm's gralloc from choosing a compressed layout).
    const USAGE: u64 = GPU_COLOR_OUTPUT
        | GPU_SAMPLED_IMAGE
        | COMPOSER_OVERLAY
        | CPU_READ_RARELY
        | CPU_WRITE_RARELY;

    pub struct Ahb {
        buffer: *mut AHardwareBuffer,
        desc: AHardwareBuffer_Desc,
        fds: Vec<OwnedFd>,
        handle: Vec<i32>,
    }

    impl Drop for Ahb {
        fn drop(&mut self) {
            // SAFETY: the buffer was allocated by AHardwareBuffer_allocate and is released once.
            unsafe { AHardwareBuffer_release(self.buffer) }
        }
    }

    impl Ahb {
        pub fn allocate(width: u32, height: u32) -> Result<Self, String> {
            let want = AHardwareBuffer_Desc {
                width,
                height,
                layers: 1,
                format: FORMAT_RGBA8888,
                usage: USAGE,
                ..Default::default()
            };
            let mut buffer = std::ptr::null_mut();
            // SAFETY: valid descriptor and out pointer.
            let r = unsafe { AHardwareBuffer_allocate(&want, &mut buffer) };
            if r != 0 || buffer.is_null() {
                return Err(format!(
                    "AHardwareBuffer_allocate {width}x{height} usage 0x{USAGE:x}: {r}"
                ));
            }
            let mut desc = AHardwareBuffer_Desc::default();
            // SAFETY: buffer is live; desc is a valid out pointer.
            unsafe { AHardwareBuffer_describe(buffer, &mut desc) };
            // The native handle's fds: send the buffer to ourselves.
            let (a, b) = UnixStream::pair().map_err(|e| e.to_string())?;
            // SAFETY: buffer is live; `a` is an open Unix socket for the call.
            let r = unsafe { AHardwareBuffer_sendHandleToUnixSocket(buffer, a.as_raw_fd()) };
            if r != 0 {
                // SAFETY: release the buffer allocated above, once.
                unsafe { AHardwareBuffer_release(buffer) };
                return Err(format!("AHardwareBuffer_sendHandleToUnixSocket: {r}"));
            }
            drop(a);
            let mut blob = vec![0u8; 4096];
            let (n, fds) = fdpass::recv(&b, &mut blob).map_err(|e| e.to_string())?;
            let handle: Vec<i32> = blob[..n]
                .chunks_exact(4)
                .map(|c| i32::from_le_bytes(c.try_into().unwrap()))
                .collect();
            let ahb = Ahb {
                buffer,
                desc,
                fds,
                handle,
            };
            if ahb.fds.is_empty() {
                return Err(format!("the buffer's handle came without fds ({n} bytes)"));
            }
            Ok(ahb)
        }

        fn lock(&mut self, usage: u64) -> Result<&mut [u8], String> {
            let mut addr = std::ptr::null_mut();
            // SAFETY: buffer is live; no fence; whole buffer; addr is a valid out pointer.
            let r = unsafe {
                AHardwareBuffer_lock(self.buffer, usage, -1, std::ptr::null(), &mut addr)
            };
            if r != 0 || addr.is_null() {
                return Err(format!("AHardwareBuffer_lock: {r}"));
            }
            let len = self.desc.stride as usize * 4 * self.desc.height as usize;
            // SAFETY: a locked RGBA8 buffer maps stride × height pixels at addr until unlock.
            Ok(unsafe { std::slice::from_raw_parts_mut(addr.cast::<u8>(), len) })
        }

        fn unlock(&mut self) {
            // SAFETY: called once after each successful lock.
            unsafe { AHardwareBuffer_unlock(self.buffer, std::ptr::null_mut()) };
        }
    }

    impl super::Shared for Ahb {
        fn stride(&self) -> u32 {
            self.desc.stride * 4
        }
        fn fd(&self) -> RawFd {
            self.fds[0].as_raw_fd()
        }
        fn write_rows(&mut self, f: &mut dyn FnMut(u32, &mut [u8])) -> Result<(), String> {
            let (w, h, stride) = (
                self.desc.width as usize * 4,
                self.desc.height,
                self.stride() as usize,
            );
            let mem = self.lock(CPU_WRITE_RARELY)?;
            for y in 0..h {
                let start = y as usize * stride;
                f(y, &mut mem[start..start + w]);
            }
            self.unlock();
            Ok(())
        }
        fn read_pixel(&mut self, x: u32, y: u32) -> Result<[u8; 4], String> {
            let stride = self.stride() as usize;
            let mem = self.lock(CPU_READ_RARELY)?;
            let at = y as usize * stride + x as usize * 4;
            let px = mem[at..at + 4].try_into().unwrap();
            self.unlock();
            Ok(px)
        }
        fn describe(&self) -> String {
            // GraphicBuffer::flatten: magic, w, h, stride, format, layers, usage lo, id hi/lo,
            // generation, numFds, numInts, usage hi, then the handle's ints (gralloc private).
            let ints: Vec<String> = self
                .handle
                .iter()
                .skip(13)
                .take(24)
                .map(|v| format!("{v:#x}"))
                .collect();
            format!(
                "AHB {}x{} stride {} px, usage 0x{:x}, {} fd(s), handle header {:?}, gralloc ints [{}]",
                self.desc.width,
                self.desc.height,
                self.desc.stride,
                self.desc.usage,
                self.fds.len(),
                self.handle.iter().take(13).collect::<Vec<_>>(),
                ints.join(" ")
            )
        }
    }
}
