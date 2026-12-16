//! Headless presenter: keeps a copy of every layer, updated only where damaged (like the
//! Android AHB swapchains), and composites them into an RGBA framebuffer for screenshots.

use std::collections::HashMap;

use burrow_compositor::{
    Layer, LayerId, Physical, Presenter, Rectangle, ShmContent, ShmFormat, Size,
};

/// A layer's pixels, converted to RGBA (premultiplied, as clients send them).
struct LayerBuf {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

/// Damage-copy statistics: what an Android presenter would copy into its AHBs.
#[derive(Clone, Copy, Debug, Default)]
pub struct CopyStats {
    pub frames: u64,
    pub copied_px: u64,
}

#[derive(Default)]
pub struct HeadlessPresenter {
    width: usize,
    height: usize,
    fb: Vec<u8>,
    layers: HashMap<LayerId, LayerBuf>,
    frame: Vec<Layer>,
    /// The layers of the last frame, bottom to top.
    pub last_frame: Vec<Layer>,
    pub stats: CopyStats,
}

impl HeadlessPresenter {
    /// The composited output of the last frame: `width × height` RGBA pixels, opaque.
    /// Composited on demand: per frame the presenter only does the damage copy, like the
    /// Android one.
    pub fn framebuffer(&mut self) -> (usize, usize, &[u8]) {
        self.composite();
        (self.width, self.height, &self.fb)
    }

    fn composite(&mut self) {
        for px in self.fb.chunks_exact_mut(4) {
            px.copy_from_slice(&[0, 0, 0, 255]);
        }
        for layer in &self.last_frame {
            let Some(buf) = self.layers.get(&layer.id) else {
                continue;
            };
            let dst = layer.dst;
            let (sx, sy) = (layer.src.loc.x, layer.src.loc.y);
            let (sw, sh) = (layer.src.size.w, layer.src.size.h);
            if dst.size.w <= 0 || dst.size.h <= 0 || sw <= 0.0 || sh <= 0.0 {
                continue;
            }
            for y in dst.loc.y.max(0)..(dst.loc.y + dst.size.h).min(self.height as i32) {
                // Nearest-neighbour sample of the source crop.
                let v = sy + ((y - dst.loc.y) as f64 + 0.5) * sh / dst.size.h as f64;
                let by = v as usize;
                if by >= buf.height {
                    continue;
                }
                for x in dst.loc.x.max(0)..(dst.loc.x + dst.size.w).min(self.width as i32) {
                    let u = sx + ((x - dst.loc.x) as f64 + 0.5) * sw / dst.size.w as f64;
                    let bx = u as usize;
                    if bx >= buf.width {
                        continue;
                    }
                    let s = &buf.rgba[(by * buf.width + bx) * 4..][..4];
                    let d = &mut self.fb[(y as usize * self.width + x as usize) * 4..][..4];
                    if layer.opaque || s[3] == 255 {
                        d[..3].copy_from_slice(&s[..3]);
                    } else {
                        // Premultiplied "over".
                        let inv = 255 - s[3] as u32;
                        for c in 0..3 {
                            d[c] = (s[c] as u32 + (d[c] as u32 * inv + 127) / 255).min(255) as u8;
                        }
                    }
                }
            }
        }
    }
}

/// Converts one pixel of `format` to RGBA. `None` for formats we do not advertise.
fn to_rgba(p: &[u8], format: ShmFormat) -> Option<[u8; 4]> {
    Some(match format {
        // Little-endian 32-bit words: ARGB8888 is B, G, R, A in memory.
        ShmFormat::Argb8888 => [p[2], p[1], p[0], p[3]],
        ShmFormat::Xrgb8888 => [p[2], p[1], p[0], 255],
        ShmFormat::Abgr8888 => [p[0], p[1], p[2], p[3]],
        ShmFormat::Xbgr8888 => [p[0], p[1], p[2], 255],
        _ => return None,
    })
}

impl Presenter for HeadlessPresenter {
    fn begin(&mut self, output: Size<i32, Physical>) {
        let (w, h) = (output.w.max(1) as usize, output.h.max(1) as usize);
        if (w, h) != (self.width, self.height) {
            self.width = w;
            self.height = h;
            self.fb = vec![0; w * h * 4];
        }
        self.frame.clear();
    }

    fn layer(&mut self, layer: &Layer, content: Option<ShmContent<'_>>) -> bool {
        self.frame.push(*layer);
        if let Some(rgba) = layer.solid {
            // A single-pixel buffer: a 1×1 layer the composite stretches over `dst`.
            let px = rgba.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
            self.layers.insert(
                layer.id,
                LayerBuf {
                    width: 1,
                    height: 1,
                    rgba: px.to_vec(),
                },
            );
            return true;
        }
        let Some(c) = content else { return true };
        let (w, h) = (c.width as usize, c.height as usize);
        let buf = self.layers.entry(layer.id).or_insert(LayerBuf {
            width: 0,
            height: 0,
            rgba: Vec::new(),
        });
        let full = [Rectangle::from_size((c.width, c.height).into())];
        // A new size means a new allocation: copy all of it, whatever the damage says.
        let damage = if (buf.width, buf.height) != (w, h) {
            buf.width = w;
            buf.height = h;
            buf.rgba = vec![0; w * h * 4];
            &full[..]
        } else {
            c.damage
        };
        let stride = c.stride as usize;
        for r in damage {
            let x0 = r.loc.x.clamp(0, c.width) as usize;
            let y0 = r.loc.y.clamp(0, c.height) as usize;
            let x1 = (r.loc.x + r.size.w).clamp(0, c.width) as usize;
            let y1 = (r.loc.y + r.size.h).clamp(0, c.height) as usize;
            for y in y0..y1 {
                let src = &c.data[y * stride + x0 * 4..y * stride + x1 * 4];
                let dst = &mut buf.rgba[(y * w + x0) * 4..(y * w + x1) * 4];
                for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
                    if let Some(px) = to_rgba(s, c.format) {
                        d.copy_from_slice(&px);
                    }
                }
            }
            self.stats.copied_px += ((x1 - x0) * (y1 - y0)) as u64;
        }
        true
    }

    fn end(&mut self) -> bool {
        let frame = &self.frame;
        self.layers
            .retain(|id, _| frame.iter().any(|l| l.id == *id));
        self.stats.frames += 1;
        self.last_frame.clone_from(&self.frame);
        true
    }
}
