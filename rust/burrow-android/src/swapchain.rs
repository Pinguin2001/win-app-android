//! Damage-copy swapchain bookkeeping for one layer (SPEC §6.6 Buffers): up to three display
//! buffers, each knowing which rectangles it misses relative to the latest content, so a
//! frame copies only `damage ∪ what that buffer missed`. Platform-agnostic (generic over the
//! buffer and fence types) so it is unit-tested on desktop.

use burrow_compositor::{BufferCoords, Rectangle};

pub type Rect = Rectangle<i32, BufferCoords>;

/// At most this many buffers per layer (§6.6 Memory).
pub const MAX_BUFFERS: usize = 3;
/// Beyond this many stale rectangles a buffer keeps only their bounding box.
const MAX_RECTS: usize = 16;

enum State<F> {
    /// Ours to write once the fence (if any) signals.
    Free(Option<F>),
    /// Handed to the display: on screen, or replaced and waiting for its release fence.
    Busy,
}

struct Slot<B, F> {
    buffer: B,
    /// Regions this buffer misses relative to the latest content.
    stale: Vec<Rect>,
    state: State<F>,
}

/// A buffer ready to be written: copy `region` into it, then call [`Swapchain::presented`].
pub struct Acquired<'a, B, F> {
    pub index: usize,
    pub buffer: &'a B,
    /// Its release fence, to wait on before writing.
    pub fence: Option<F>,
    /// What to copy: the frame's damage plus what this buffer missed before.
    pub region: Vec<Rect>,
}

pub struct Swapchain<B, F> {
    slots: Vec<Slot<B, F>>,
    size: (i32, i32),
    format: u32,
    /// Index of the buffer currently set on the layer.
    front: Option<usize>,
    /// Bumped whenever the buffers are reallocated, so late release events are ignored.
    generation: u64,
}

impl<B, F> Default for Swapchain<B, F> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            size: (0, 0),
            format: 0,
            front: None,
            generation: 0,
        }
    }
}

fn bounding(rects: &[Rect]) -> Rect {
    let mut r = rects[0];
    for o in &rects[1..] {
        r = r.merge(*o);
    }
    r
}

fn add_rects(list: &mut Vec<Rect>, add: &[Rect]) {
    list.extend_from_slice(add);
    if list.len() > MAX_RECTS {
        let b = bounding(list);
        list.clear();
        list.push(b);
    }
}

impl<B, F> Swapchain<B, F> {
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The buffer on the layer now (to set again on a new surface control).
    pub fn front(&self) -> Option<&B> {
        self.front.map(|i| &self.slots[i].buffer)
    }

    /// Picks a buffer for content of `size` and `format` with `damage`, allocating one with
    /// `alloc` if needed. `None` if every buffer is still held by the display: the caller
    /// declines the frame and the compositor retries.
    pub fn acquire(
        &mut self,
        size: (i32, i32),
        format: u32,
        damage: &[Rect],
        alloc: impl FnOnce() -> Option<B>,
    ) -> Option<Acquired<'_, B, F>> {
        if size != self.size || format != self.format {
            // New size or format: new buffers (the display keeps its own references to the
            // old ones while it needs them).
            self.slots.clear();
            self.front = None;
            self.size = size;
            self.format = format;
            self.generation += 1;
        }
        let full = Rectangle::from_size(size.into());
        let index = match self
            .slots
            .iter()
            .position(|s| matches!(s.state, State::Free(_)))
        {
            Some(i) => i,
            None if self.slots.len() < MAX_BUFFERS => {
                self.slots.push(Slot {
                    buffer: alloc()?,
                    stale: vec![full],
                    state: State::Free(None),
                });
                self.slots.len() - 1
            }
            None => return None,
        };
        let slot = &mut self.slots[index];
        // The fence goes to the writer; the slot stays free until `presented`.
        let fence = match &mut slot.state {
            State::Free(f) => f.take(),
            State::Busy => None,
        };
        let mut region = slot.stale.clone();
        add_rects(&mut region, damage);
        let region = if region.contains(&full) {
            vec![full]
        } else {
            region
        };
        Some(Acquired {
            index,
            buffer: &self.slots[index].buffer,
            fence,
            region,
        })
    }

    /// `index` was written with the frame's `damage` and set on the layer. Returns the
    /// previous front buffer, whose release fence the display reports later
    /// ([`Swapchain::released`]).
    pub fn presented(&mut self, index: usize, damage: &[Rect]) -> Option<usize> {
        for (i, s) in self.slots.iter_mut().enumerate() {
            if i == index {
                s.stale.clear();
                s.state = State::Busy;
            } else {
                add_rects(&mut s.stale, damage);
            }
        }
        let previous = self.front.replace(index);
        previous.filter(|&p| p != index)
    }

    /// The display released buffer `index` of `generation`; `fence` signals when it is done.
    pub fn released(&mut self, generation: u64, index: usize, fence: Option<F>) {
        if generation == self.generation
            && Some(index) != self.front
            && let Some(s) = self.slots.get_mut(index)
        {
            s.state = State::Free(fence);
        }
    }

    /// The display surface went away: every buffer but the front one is free again.
    pub fn reset_display(&mut self) {
        for (i, s) in self.slots.iter_mut().enumerate() {
            if Some(i) != self.front {
                s.state = State::Free(None);
            }
        }
    }
}

/// Copies `rects` of a client buffer into a display buffer, converting byte order: Wayland
/// ARGB/XRGB8888 are B, G, R, A in memory and need a swap into RGBA; ABGR/XBGR8888 are
/// already R, G, B, A and are a plain row copy (what the patched KWin sends, ADR-0005).
pub fn copy_rects(
    src: &[u8],
    src_stride: usize,
    dst: &mut [u8],
    dst_stride: usize,
    size: (i32, i32),
    rects: &[Rect],
    swap_rb: bool,
) -> u64 {
    let mut copied = 0u64;
    for r in rects {
        let x0 = r.loc.x.clamp(0, size.0) as usize;
        let y0 = r.loc.y.clamp(0, size.1) as usize;
        let x1 = (r.loc.x + r.size.w).clamp(0, size.0) as usize;
        let y1 = (r.loc.y + r.size.h).clamp(0, size.1) as usize;
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        for y in y0..y1 {
            let s = &src[y * src_stride + x0 * 4..y * src_stride + x1 * 4];
            let d = &mut dst[y * dst_stride + x0 * 4..y * dst_stride + x1 * 4];
            if swap_rb {
                for (sp, dp) in s.chunks_exact(4).zip(d.chunks_exact_mut(4)) {
                    dp[0] = sp[2];
                    dp[1] = sp[1];
                    dp[2] = sp[0];
                    dp[3] = sp[3];
                }
            } else {
                d.copy_from_slice(s);
            }
        }
        copied += ((x1 - x0) * (y1 - y0)) as u64;
    }
    copied
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rectangle::new((x, y).into(), (w, h).into())
    }

    type Chain = Swapchain<u32, &'static str>;

    #[test]
    fn first_frame_copies_everything_then_only_what_each_buffer_missed() {
        let mut c = Chain::default();
        let mut next = 0;
        let mut alloc = || {
            next += 1;
            Some(next)
        };
        let a = c
            .acquire((100, 50), 1, &[rect(1, 1, 2, 2)], &mut alloc)
            .unwrap();
        assert_eq!(
            a.region,
            vec![rect(0, 0, 100, 50)],
            "a new buffer is all stale"
        );
        let i0 = a.index;
        assert_eq!(c.presented(i0, &[rect(1, 1, 2, 2)]), None);

        // Second frame: buffer 0 is busy, a second one is allocated (all stale again).
        let a = c
            .acquire((100, 50), 1, &[rect(10, 10, 5, 5)], &mut alloc)
            .unwrap();
        let i1 = a.index;
        assert_ne!(i1, i0);
        assert_eq!(a.region, vec![rect(0, 0, 100, 50)]);
        assert_eq!(c.presented(i1, &[rect(10, 10, 5, 5)]), Some(i0));

        // Buffer 0 is released: it missed frame 2's damage, plus the new damage.
        c.released(c.generation(), i0, Some("fence"));
        let a = c
            .acquire((100, 50), 1, &[rect(20, 20, 1, 1)], &mut alloc)
            .unwrap();
        assert_eq!(a.index, i0);
        assert_eq!(a.fence, Some("fence"));
        assert_eq!(a.region, vec![rect(10, 10, 5, 5), rect(20, 20, 1, 1)]);
    }

    #[test]
    fn declines_when_all_buffers_are_held() {
        let mut c = Chain::default();
        for i in 0..MAX_BUFFERS as u32 {
            let a = c.acquire((8, 8), 1, &[], || Some(i)).unwrap();
            let idx = a.index;
            c.presented(idx, &[]);
        }
        assert!(c.acquire((8, 8), 1, &[], || Some(99)).is_none());
    }

    #[test]
    fn new_size_reallocates_and_ignores_old_releases() {
        let mut c = Chain::default();
        let a = c.acquire((8, 8), 1, &[], || Some(1)).unwrap();
        let i = a.index;
        c.presented(i, &[]);
        let old_generation = c.generation();
        let a = c.acquire((16, 8), 1, &[], || Some(2)).unwrap();
        assert_eq!(a.region, vec![rect(0, 0, 16, 8)]);
        let i = a.index;
        c.presented(i, &[]);
        c.released(old_generation, 0, None); // from the old buffers: ignored
        assert!(
            c.acquire((16, 8), 1, &[], || Some(3)).is_some(),
            "a second buffer is allocated"
        );
    }

    #[test]
    fn many_rects_collapse_to_their_bounding_box() {
        let mut list = Vec::new();
        let rects: Vec<Rect> = (0..20).map(|i| rect(i * 10, i, 2, 2)).collect();
        add_rects(&mut list, &rects);
        assert_eq!(list, vec![rect(0, 0, 192, 21)]);
    }

    #[test]
    fn copy_swaps_red_and_blue_for_argb_only() {
        // One BGRA pixel at (1, 0) in a 2×1 buffer.
        let src = [0, 0, 0, 0, 10, 20, 30, 255];
        let mut dst = [0u8; 8];
        copy_rects(&src, 8, &mut dst, 8, (2, 1), &[rect(1, 0, 1, 1)], true);
        assert_eq!(dst, [0, 0, 0, 0, 30, 20, 10, 255]);
        let mut dst = [0u8; 8];
        copy_rects(&src, 8, &mut dst, 8, (2, 1), &[rect(0, 0, 2, 1)], false);
        assert_eq!(dst, src);
    }
}
