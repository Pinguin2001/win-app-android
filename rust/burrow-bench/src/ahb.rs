//! `burrow-bench ahb`: what one damage copy into an `AHardwareBuffer` costs, split into its
//! parts (M2 run 7: a ~2 kPx copy into a 2800×1752 buffer took as long as a full frame).
//!
//! 1. Copy kernels on plain memory (any platform): memcpy, the old byte-wise BGRA↔RGBA swap,
//!    the presenter's word-wise swap ([`pixels::copy_row`]), on one and two threads.
//! 2. Android only: `AHardwareBuffer` lock / copy / unlock, timed separately, per buffer size,
//!    usage flags and damage size (the whole buffer, or a 64×32 rectangle).
//!
//! One JSON line per case. Usage: `burrow-bench ahb [--iterations N] [--size WxH]...`

use std::time::Instant;

use crate::percentile;
use crate::pixels;

pub struct Args {
    pub iterations: usize,
    pub sizes: Vec<(usize, usize)>,
}

pub fn parse(mut it: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut a = Args {
        iterations: 60,
        sizes: Vec::new(),
    };
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--iterations" => {
                a.iterations = value()?.parse().map_err(|e| format!("--iterations: {e}"))?
            }
            "--size" => {
                let v = value()?;
                let (w, h) = v
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                    .ok_or_else(|| format!("--size {v}: expected WxH"))?;
                a.sizes.push((w, h));
            }
            "-h" | "--help" => {
                return Err("usage: burrow-bench ahb [--iterations N] [--size WxH]...".into());
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if a.iterations == 0 {
        return Err("--iterations must be > 0".into());
    }
    if a.sizes.is_empty() {
        // Tab S9 full screen, a quarter of it, the run-7 animation layer, a small window.
        a.sizes = vec![(2800, 1752), (1400, 876), (820, 513), (256, 256)];
    }
    Ok(a)
}

/// p50/p95 in µs (one decimal) of samples in µs.
fn p50_p95(samples: &mut [f64]) -> (f64, f64) {
    samples.sort_by(f64::total_cmp);
    let r = |v: f64| (v * 10.0).round() / 10.0;
    (r(percentile(samples, 50.0)), r(percentile(samples, 95.0)))
}

/// The copy before the word-wise kernel (M2 run 7), for comparison.
fn swap_bytes(src: &[u8], dst: &mut [u8]) {
    for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
}

#[derive(Clone, Copy)]
enum Kernel {
    Memcpy,
    SwapBytes,
    SwapWords,
}

impl Kernel {
    fn name(self) -> &'static str {
        match self {
            Kernel::Memcpy => "memcpy",
            Kernel::SwapBytes => "swap_bytes",
            Kernel::SwapWords => "swap_words",
        }
    }
    fn row(self, s: &[u8], d: &mut [u8]) {
        match self {
            Kernel::Memcpy => pixels::copy_row(s, d, false),
            Kernel::SwapBytes => swap_bytes(s, d),
            Kernel::SwapWords => pixels::copy_row(s, d, true),
        }
    }
}

/// Copies `w × h` pixels row by row, split over `threads` scoped threads.
fn copy_rows(
    kernel: Kernel,
    src: &[u8],
    dst: &mut [u8],
    w: usize,
    h: usize,
    stride: usize,
    threads: usize,
) {
    let row = w * 4;
    let rows_per = h.div_ceil(threads);
    if threads == 1 {
        for y in 0..h {
            kernel.row(
                &src[y * stride..y * stride + row],
                &mut dst[y * stride..][..row],
            );
        }
        return;
    }
    std::thread::scope(|scope| {
        for (i, chunk) in dst.chunks_mut(rows_per * stride).enumerate() {
            let src = &src[i * rows_per * stride..];
            scope.spawn(move || {
                for (y, d) in chunk.chunks_mut(stride).enumerate() {
                    if d.len() >= row {
                        kernel.row(&src[y * stride..y * stride + row], &mut d[..row]);
                    }
                }
            });
        }
    });
}

fn kernels(a: &Args) {
    for &(w, h) in &a.sizes {
        let stride = w * 4;
        let src: Vec<u8> = (0..stride * h).map(|i| i as u8).collect();
        let mut dst = vec![0u8; stride * h];
        for kernel in [Kernel::Memcpy, Kernel::SwapBytes, Kernel::SwapWords] {
            for threads in [1, 2] {
                copy_rows(kernel, &src, &mut dst, w, h, stride, threads); // warm-up
                let mut us: Vec<f64> = (0..a.iterations)
                    .map(|_| {
                        let t = Instant::now();
                        copy_rows(kernel, &src, &mut dst, w, h, stride, threads);
                        t.elapsed().as_secs_f64() * 1e6
                    })
                    .collect();
                let (p50, p95) = p50_p95(&mut us);
                let mpx_s = (w * h) as f64 / p50.max(0.1);
                println!(
                    "{}",
                    serde_json::json!({
                        "op": "kernel", "kernel": kernel.name(), "threads": threads,
                        "w": w, "h": h, "p50_us": p50, "p95_us": p95,
                        "mpx_per_s": mpx_s.round(),
                    })
                );
            }
        }
    }
}

pub fn run(a: &Args) -> Result<(), String> {
    kernels(a);
    #[cfg(target_os = "android")]
    android::buffers(a)?;
    #[cfg(not(target_os = "android"))]
    println!(
        "{}",
        serde_json::json!({ "op": "ahb", "skipped": "AHardwareBuffer cases run on Android only" })
    );
    Ok(())
}

#[cfg(target_os = "android")]
#[allow(unsafe_code, non_camel_case_types)]
mod android {
    //! `AHardwareBuffer` FFI (`android/hardware_buffer.h`, API 26+), bench-local.

    use std::ffi::{c_int, c_void};
    use std::time::Instant;

    use super::{Args, Kernel, p50_p95};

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

    #[repr(C)]
    struct ARect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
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
            rect: *const ARect,
            out: *mut *mut c_void,
        ) -> c_int;
        fn AHardwareBuffer_unlock(buffer: *mut AHardwareBuffer, fence: *mut i32) -> c_int;
    }

    const FORMAT_RGBX: u32 = 2;
    const CPU_WRITE_RARELY: u64 = 2 << 4;
    const CPU_WRITE_OFTEN: u64 = 3 << 4;
    const GPU_SAMPLED: u64 = 1 << 8;
    const COMPOSER_OVERLAY: u64 = 1 << 11;

    /// The presenter's usage first (`ndk.rs` `HardwareBuffer::allocate`), then variants.
    const USAGES: [(&str, u64, u64); 3] = [
        (
            "presenter",
            CPU_WRITE_OFTEN | GPU_SAMPLED | COMPOSER_OVERLAY,
            CPU_WRITE_OFTEN,
        ),
        (
            "write_rarely",
            CPU_WRITE_RARELY | GPU_SAMPLED | COMPOSER_OVERLAY,
            CPU_WRITE_RARELY,
        ),
        ("no_overlay", CPU_WRITE_OFTEN | GPU_SAMPLED, CPU_WRITE_OFTEN),
    ];

    struct Buffer(*mut AHardwareBuffer, u32);

    impl Buffer {
        fn allocate(w: usize, h: usize, usage: u64) -> Option<Self> {
            let desc = AHardwareBuffer_Desc {
                width: w as u32,
                height: h as u32,
                layers: 1,
                format: FORMAT_RGBX,
                usage,
                ..Default::default()
            };
            let mut b = std::ptr::null_mut();
            // SAFETY: valid descriptor and out-pointer; we own the returned reference.
            if unsafe { AHardwareBuffer_allocate(&desc, &mut b) } != 0 || b.is_null() {
                return None;
            }
            let mut d = AHardwareBuffer_Desc::default();
            // SAFETY: `b` is live; `d` is a valid out-pointer.
            unsafe { AHardwareBuffer_describe(b, &mut d) };
            Some(Self(b, d.stride))
        }
    }

    impl Drop for Buffer {
        fn drop(&mut self) {
            // SAFETY: we own the reference from allocate.
            unsafe { AHardwareBuffer_release(self.0) }
        }
    }

    /// One case: lock `rect`, copy it with the presenter's kernel, unlock; each part timed.
    fn case(
        a: &Args,
        (w, h): (usize, usize),
        (usage_name, usage, lock_usage): (&str, u64, u64),
        (region, rw, rh): (&str, usize, usize),
        src: &[u8],
    ) -> Result<(), String> {
        let t = Instant::now();
        let Some(buf) = Buffer::allocate(w, h, usage) else {
            println!(
                "{}",
                serde_json::json!({ "op": "ahb", "w": w, "h": h, "usage": usage_name, "error": "allocate failed" })
            );
            return Ok(());
        };
        let alloc_us = t.elapsed().as_secs_f64() * 1e6;
        let stride = buf.1 as usize * 4;
        let (x0, y0) = ((w - rw) / 2, (h - rh) / 2);
        let rect = ARect {
            left: x0 as i32,
            top: y0 as i32,
            right: (x0 + rw) as i32,
            bottom: (y0 + rh) as i32,
        };
        let (mut lock, mut copy, mut unlock) = (Vec::new(), Vec::new(), Vec::new());
        for i in 0..a.iterations + 3 {
            let mut addr = std::ptr::null_mut();
            let t0 = Instant::now();
            // SAFETY: live buffer, no fence, valid rect and out-pointer.
            let r = unsafe { AHardwareBuffer_lock(buf.0, lock_usage, -1, &rect, &mut addr) };
            if r != 0 || addr.is_null() {
                return Err(format!("lock {w}x{h} {usage_name}: {r}"));
            }
            let t1 = Instant::now();
            // SAFETY: while locked, `addr` maps stride × height bytes of the buffer.
            let dst = unsafe { std::slice::from_raw_parts_mut(addr.cast::<u8>(), stride * h) };
            let row = rw * 4;
            for y in y0..y0 + rh {
                let s = &src[y * w * 4 + x0 * 4..][..row];
                Kernel::SwapWords.row(s, &mut dst[y * stride + x0 * 4..][..row]);
            }
            let t2 = Instant::now();
            // SAFETY: paired with the lock above; synchronous unlock (null fence).
            unsafe { AHardwareBuffer_unlock(buf.0, std::ptr::null_mut()) };
            let t3 = Instant::now();
            if i >= 3 {
                // The first rounds include first-touch page faults.
                lock.push((t1 - t0).as_secs_f64() * 1e6);
                copy.push((t2 - t1).as_secs_f64() * 1e6);
                unlock.push((t3 - t2).as_secs_f64() * 1e6);
            }
        }
        let (l50, l95) = p50_p95(&mut lock);
        let (c50, c95) = p50_p95(&mut copy);
        let (u50, u95) = p50_p95(&mut unlock);
        println!(
            "{}",
            serde_json::json!({
                "op": "ahb", "w": w, "h": h, "stride": buf.1, "usage": usage_name,
                "region": region, "px": rw * rh, "n": a.iterations,
                "alloc_us": alloc_us.round(),
                "lock_p50_us": l50, "lock_p95_us": l95,
                "copy_p50_us": c50, "copy_p95_us": c95,
                "unlock_p50_us": u50, "unlock_p95_us": u95,
            })
        );
        Ok(())
    }

    pub fn buffers(a: &Args) -> Result<(), String> {
        for &(w, h) in &a.sizes {
            let src: Vec<u8> = (0..w * h * 4).map(|i| i as u8).collect();
            for usage in USAGES {
                for region in [("full", w, h), ("64x32", 64.min(w), 32.min(h))] {
                    case(a, (w, h), usage, region, &src)?;
                }
            }
        }
        Ok(())
    }
}
