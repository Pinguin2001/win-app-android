//! SPIKE-8 Stage B, step 2 (ADR-0005, ADR-0014): the wire for handing one host graphics
//! buffer (an `AHardwareBuffer`'s dmabuf) to a guest process over a Unix socket, and the
//! guest's answer. The buffer's fd travels as `SCM_RIGHTS` beside [`Offer`]'s bytes.
//!
//! This is the spike's own small format, to learn whether Turnip/KGSL under Zink can render
//! into a host buffer. The session path will carry the same facts in a Wayland protocol
//! (`burrow_hwbuffer_v1`).
//!
//! Layout, little-endian:
//! - [`Offer`] (host → guest, 40 bytes): `"BHB1"`, width, height, stride in bytes, DRM fourcc,
//!   offset, DRM modifier (u64), the pattern seed, reserved.
//! - [`Answer`] (guest → host, 24 bytes): `"BHBA"`, status, the pattern pixels the guest read
//!   back that matched (of [`PATTERN_SAMPLES`]), the colour it then drew (RGBA8), GPU time in µs,
//!   reserved.

/// `DRM_FORMAT_ABGR8888` (`AB24`): bytes R, G, B, A in memory, as `AHARDWAREBUFFER_FORMAT_R8G8B8A8_UNORM`.
pub const DRM_FORMAT_ABGR8888: u32 = u32::from_le_bytes(*b"AB24");
/// `DRM_FORMAT_MOD_LINEAR`.
pub const DRM_FORMAT_MOD_LINEAR: u64 = 0;
/// `DRM_FORMAT_MOD_INVALID`: the importer decides (no modifier given).
pub const DRM_FORMAT_MOD_INVALID: u64 = 0x00ff_ffff_ffff_ffff;

/// How many pattern pixels the guest checks (a fixed grid, see [`sample_points`]).
pub const PATTERN_SAMPLES: u32 = 16;
/// The colour the guest draws over the whole buffer, RGBA8 as bytes in memory.
pub const DRAW_RGBA: [u8; 4] = [0x33, 0x66, 0x99, 0xff];

const OFFER_MAGIC: &[u8; 4] = b"BHB1";
const ANSWER_MAGIC: &[u8; 4] = b"BHBA";

/// The host's buffer, as the guest needs it to import it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub fourcc: u32,
    pub offset: u32,
    pub modifier: u64,
    pub seed: u32,
}

impl Offer {
    pub const LEN: usize = 40;

    pub fn encode(&self) -> [u8; Self::LEN] {
        let mut b = [0u8; Self::LEN];
        b[0..4].copy_from_slice(OFFER_MAGIC);
        for (i, v) in [
            self.width,
            self.height,
            self.stride,
            self.fourcc,
            self.offset,
        ]
        .into_iter()
        .enumerate()
        {
            b[4 + i * 4..8 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        b[24..32].copy_from_slice(&self.modifier.to_le_bytes());
        b[32..36].copy_from_slice(&self.seed.to_le_bytes());
        b
    }

    pub fn decode(b: &[u8]) -> Result<Self, String> {
        if b.len() != Self::LEN || &b[0..4] != OFFER_MAGIC {
            return Err(format!("not a buffer offer ({} bytes)", b.len()));
        }
        let u = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let o = Offer {
            width: u(4),
            height: u(8),
            stride: u(12),
            fourcc: u(16),
            offset: u(20),
            modifier: u64::from_le_bytes(b[24..32].try_into().unwrap()),
            seed: u(32),
        };
        if o.width == 0 || o.height == 0 || o.width > 16384 || o.height > 16384 {
            return Err(format!("bad size {}x{}", o.width, o.height));
        }
        if (o.stride as u64) < o.width as u64 * 4 {
            return Err(format!("stride {} below width {} × 4", o.stride, o.width));
        }
        Ok(o)
    }
}

/// What the guest managed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Imported, read the pattern, drew [`DRAW_RGBA`] and finished.
    Drawn = 0,
    /// EGL or GL is missing something (details on the guest's stderr).
    NoEgl = 1,
    /// The EGLImage import failed.
    ImportFailed = 2,
    /// The import worked but the framebuffer is not complete (cannot render into it).
    NotRenderable = 3,
}

impl Status {
    fn from_u32(v: u32) -> Result<Self, String> {
        Ok(match v {
            0 => Status::Drawn,
            1 => Status::NoEgl,
            2 => Status::ImportFailed,
            3 => Status::NotRenderable,
            _ => return Err(format!("unknown status {v}")),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: Status,
    /// Pattern pixels read back correctly through the GPU (of [`PATTERN_SAMPLES`]).
    pub matched: u32,
    pub drawn_rgba: [u8; 4],
    pub gpu_micros: u32,
}

impl Answer {
    pub const LEN: usize = 24;

    pub fn encode(&self) -> [u8; Self::LEN] {
        let mut b = [0u8; Self::LEN];
        b[0..4].copy_from_slice(ANSWER_MAGIC);
        b[4..8].copy_from_slice(&(self.status as u32).to_le_bytes());
        b[8..12].copy_from_slice(&self.matched.to_le_bytes());
        b[12..16].copy_from_slice(&self.drawn_rgba);
        b[16..20].copy_from_slice(&self.gpu_micros.to_le_bytes());
        b
    }

    pub fn decode(b: &[u8]) -> Result<Self, String> {
        if b.len() != Self::LEN || &b[0..4] != ANSWER_MAGIC {
            return Err(format!("not a buffer answer ({} bytes)", b.len()));
        }
        let u = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        Ok(Answer {
            status: Status::from_u32(u(4))?,
            matched: u(8),
            drawn_rgba: b[12..16].try_into().unwrap(),
            gpu_micros: u(16),
        })
    }
}

/// The host's test pattern: RGBA8 of pixel (x, y) for `seed`. Distinct per pixel and seed, and
/// opaque, so a wrong stride, swapped channels or a stale buffer all show.
pub fn pattern(seed: u32, x: u32, y: u32) -> [u8; 4] {
    let h = (x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77) ^ seed).rotate_left(13);
    [h as u8, (h >> 8) as u8, (h >> 16) as u8, 0xff]
}

/// The [`PATTERN_SAMPLES`] pixels the guest checks: a 4×4 grid that includes the corners.
pub fn sample_points(width: u32, height: u32) -> Vec<(u32, u32)> {
    let axis = |n: u32| [0, n / 3, 2 * n / 3, n - 1];
    let mut v = Vec::with_capacity(PATTERN_SAMPLES as usize);
    for y in axis(height) {
        for x in axis(width) {
            v.push((x, y));
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offer_round_trips_and_rejects_nonsense() {
        let o = Offer {
            width: 2800,
            height: 1752,
            stride: 2816 * 4,
            fourcc: DRM_FORMAT_ABGR8888,
            offset: 0,
            modifier: DRM_FORMAT_MOD_LINEAR,
            seed: 7,
        };
        assert_eq!(Offer::decode(&o.encode()), Ok(o));
        assert_eq!(&o.encode()[0..4], b"BHB1");
        assert_eq!(&o.encode()[16..20], b"AB24");
        let mut small = o;
        small.stride = 100;
        assert!(Offer::decode(&small.encode()).is_err());
        assert!(Offer::decode(&[0u8; 40]).is_err());
        assert!(Offer::decode(&o.encode()[..39]).is_err());
    }

    #[test]
    fn answer_round_trips() {
        let a = Answer {
            status: Status::Drawn,
            matched: 16,
            drawn_rgba: DRAW_RGBA,
            gpu_micros: 1234,
        };
        assert_eq!(Answer::decode(&a.encode()), Ok(a));
        let mut bad = a.encode();
        bad[4] = 9;
        assert!(Answer::decode(&bad).is_err());
    }

    #[test]
    fn pattern_differs_per_pixel_and_seed_and_samples_cover_the_corners() {
        assert_ne!(pattern(1, 0, 0), pattern(1, 1, 0));
        assert_ne!(pattern(1, 0, 0), pattern(1, 0, 1));
        assert_ne!(pattern(1, 5, 5), pattern(2, 5, 5));
        assert_eq!(pattern(3, 9, 9)[3], 0xff);
        let s = sample_points(100, 50);
        assert_eq!(s.len(), PATTERN_SAMPLES as usize);
        for c in [(0, 0), (99, 0), (0, 49), (99, 49)] {
            assert!(s.contains(&c), "{c:?}");
        }
    }
}
