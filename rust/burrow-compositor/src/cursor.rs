//! The pointer's image (SPEC §6.8 Cursor). The host shows it itself: on Android as the system
//! `PointerIcon` (drawn and moved by the input pipeline, no guest frame needed), or on a cursor
//! layer when the pointer is driven by touch (touchpad mode), where no system pointer is shown.

use smithay::backend::renderer::utils::RendererSurfaceStateUserData;
use smithay::input::pointer::{CursorImageStatus, CursorImageSurfaceData};
use smithay::reexports::wayland_server::protocol::wl_shm;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::wayland::compositor::{SurfaceAttributes, with_states};

use crate::shm;

/// Cursor buffers larger than this (pixels per side) are not taken; the default arrow is shown.
pub const MAX_CURSOR_SIZE: i32 = 512;

/// What the pointer should look like.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cursor {
    /// The client hid the pointer (`wl_pointer.set_cursor` with no surface).
    Hidden,
    /// A named shape, as a CSS cursor name (`default`, `text`, `pointer`, …): the host's own.
    Named(&'static str),
    /// A client-drawn image.
    Image(CursorImage),
}

/// A cursor image: the client's buffer as RGBA, and where and how large it goes on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CursorImage {
    /// Buffer size in pixels.
    pub width: i32,
    pub height: i32,
    /// `width × height × 4` bytes, R G B A, premultiplied (as `wl_shm` and Android `Bitmap`).
    pub rgba: Vec<u8>,
    /// On-screen size in physical pixels (the surface's logical size × output scale).
    pub size: (i32, i32),
    /// Hotspot in physical pixels from the image's top left.
    pub hotspot: (i32, i32),
}

/// The host's own arrow (B outline, W fill), hotspot at the tip, 12 × 19 logical pixels.
const ARROW: [&str; 19] = [
    "B           ",
    "BB          ",
    "BWB         ",
    "BWWB        ",
    "BWWWB       ",
    "BWWWWB      ",
    "BWWWWWB     ",
    "BWWWWWWB    ",
    "BWWWWWWWB   ",
    "BWWWWWWWWB  ",
    "BWWWWWWWWWB ",
    "BWWWWWWBBBBB",
    "BWWWBWWB    ",
    "BWWBBWWB    ",
    "BWB  BWWB   ",
    "BB   BWWB   ",
    "B     BWWB  ",
    "      BWWB  ",
    "       BB   ",
];

impl CursorImage {
    /// The host's arrow at an output `scale`, drawn at the next integer multiple and shown at
    /// `12 × 19 × scale` (where the system pointer is not available: touch-driven pointer).
    pub fn arrow(scale: f64) -> Self {
        let k = scale.ceil().clamp(1.0, 8.0) as usize;
        let (w, h) = (ARROW[0].len() * k, ARROW.len() * k);
        let mut rgba = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let px = match ARROW[y / k].as_bytes()[x / k] {
                    b'B' => [0, 0, 0, 255],
                    b'W' => [255, 255, 255, 255],
                    _ => [0, 0, 0, 0],
                };
                rgba[(y * w + x) * 4..][..4].copy_from_slice(&px);
            }
        }
        let px = |v: usize| ((v as f64) * scale).round() as i32;
        Self {
            width: w as i32,
            height: h as i32,
            rgba,
            size: (px(ARROW[0].len()), px(ARROW.len())),
            hotspot: (0, 0),
        }
    }
}

/// Reads the cursor `surface` into an image for an output of `scale`. `None` if it has no
/// usable shm buffer (yet).
pub(crate) fn snapshot(surface: &WlSurface, scale: f64) -> Option<CursorImage> {
    let (buffer, logical, hotspot) = with_states(surface, |states| {
        let data = states.data_map.get::<RendererSurfaceStateUserData>()?;
        let data = data.lock().unwrap();
        let buffer = data.buffer()?.clone();
        let logical = data.surface_size()?;
        let hotspot = states
            .data_map
            .get::<CursorImageSurfaceData>()
            .map(|h| h.lock().unwrap().hotspot)
            .unwrap_or_default();
        Some((buffer, logical, hotspot))
    })?;
    shm::with_content(&buffer, &[], |c| {
        if c.width > MAX_CURSOR_SIZE || c.height > MAX_CURSOR_SIZE || c.height <= 0 {
            return None;
        }
        let rgba = to_rgba(c.data, c.width, c.height, c.stride, c.format)?;
        let px = |v: i32| ((v as f64) * scale).round() as i32;
        Some(CursorImage {
            width: c.width,
            height: c.height,
            rgba,
            size: (px(logical.w).max(1), px(logical.h).max(1)),
            hotspot: (px(hotspot.x), px(hotspot.y)),
        })
    })
    .flatten()
}

/// Converts shm pixels to tightly packed RGBA. The `wl_shm` formats are little-endian words:
/// ARGB8888 is stored B G R A, ABGR8888 R G B A. `X` formats get opaque alpha.
pub(crate) fn to_rgba(
    data: &[u8],
    width: i32,
    height: i32,
    stride: i32,
    format: wl_shm::Format,
) -> Option<Vec<u8>> {
    let (w, h, stride) = (width as usize, height as usize, stride as usize);
    let (swap, opaque) = match format {
        wl_shm::Format::Argb8888 => (true, false),
        wl_shm::Format::Xrgb8888 => (true, true),
        wl_shm::Format::Abgr8888 => (false, false),
        wl_shm::Format::Xbgr8888 => (false, true),
        _ => return None,
    };
    if data.len() < stride * (h - 1) + w * 4 {
        return None;
    }
    let mut out = Vec::with_capacity(w * h * 4);
    for row in 0..h {
        for p in data[row * stride..row * stride + w * 4].chunks_exact(4) {
            let (r, b) = if swap { (p[2], p[0]) } else { (p[0], p[2]) };
            out.extend_from_slice(&[r, p[1], b, if opaque { 0xff } else { p[3] }]);
        }
    }
    Some(out)
}

/// The host-facing form of a cursor status.
pub(crate) fn resolve(status: &CursorImageStatus, scale: f64) -> Cursor {
    match status {
        CursorImageStatus::Hidden => Cursor::Hidden,
        CursorImageStatus::Named(icon) => Cursor::Named(icon.name()),
        CursorImageStatus::Surface(surface) => match snapshot(surface, scale) {
            Some(image) => Cursor::Image(image),
            // Not drawn yet (set_cursor before the first commit), or unusable: keep a pointer.
            None => Cursor::Named("default"),
        },
    }
}

/// Sends the cursor surface's frame callbacks (it is not part of the scene's surface trees).
pub(crate) fn frame_done(status: &CursorImageStatus, ms: u32) {
    if let CursorImageStatus::Surface(surface) = status {
        with_states(surface, |states| {
            for cb in states
                .cached_state
                .get::<SurfaceAttributes>()
                .current()
                .frame_callbacks
                .drain(..)
            {
                cb.done(ms);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argb_is_swizzled_to_rgba_and_stride_padding_skipped() {
        // 1×2 ARGB8888 with stride 8: pixel bytes B G R A, then 4 padding bytes.
        let data = [1, 2, 3, 4, 9, 9, 9, 9, 5, 6, 7, 8];
        let out = to_rgba(&data, 1, 2, 8, wl_shm::Format::Argb8888).unwrap();
        assert_eq!(out, vec![3, 2, 1, 4, 7, 6, 5, 8]);
    }

    #[test]
    fn x_formats_become_opaque_and_abgr_is_copied() {
        let px = [10, 20, 30, 0];
        assert_eq!(
            to_rgba(&px, 1, 1, 4, wl_shm::Format::Xbgr8888).unwrap(),
            vec![10, 20, 30, 255]
        );
        assert_eq!(
            to_rgba(&px, 1, 1, 4, wl_shm::Format::Xrgb8888).unwrap(),
            vec![30, 20, 10, 255]
        );
        assert_eq!(
            to_rgba(&px, 1, 1, 4, wl_shm::Format::Abgr8888).unwrap(),
            vec![10, 20, 30, 0]
        );
    }

    #[test]
    fn arrow_is_drawn_at_an_integer_multiple_and_shown_at_scale() {
        let a = CursorImage::arrow(1.7);
        assert_eq!((a.width, a.height), (24, 38));
        assert_eq!(a.size, (20, 32));
        assert_eq!(a.rgba.len(), 24 * 38 * 4);
        assert_eq!(&a.rgba[..4], &[0, 0, 0, 255]); // tip: outline
        assert_eq!(&a.rgba[(23 * 4)..(23 * 4 + 4)], &[0, 0, 0, 0]); // top right: clear
        assert!(ARROW.iter().all(|r| r.len() == 12));
    }

    #[test]
    fn short_data_and_other_formats_are_refused() {
        assert!(to_rgba(&[0; 7], 2, 1, 8, wl_shm::Format::Argb8888).is_none());
        assert!(to_rgba(&[0; 4], 1, 1, 4, wl_shm::Format::Rgb565).is_none());
    }
}
