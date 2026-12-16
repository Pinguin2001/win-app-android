//! Input from the UI thread (SPEC §6.8; §6.6 Threading): Kotlin (`dev.burrow.jni.InputRing`)
//! writes fixed-size records into a lock-free single-producer/single-consumer ring that lives
//! in a direct `ByteBuffer`, then wakes the compositor thread once per Android input batch.
//! The compositor thread drains the ring and feeds [`Compositor`]. No JNI call per event.
//!
//! Layout (native byte order, little-endian on every Android ABI we ship):
//!
//! | offset | field | written by |
//! |---|---|---|
//! | 0 | `tail: u32`, records written (wrapping) | producer (release) |
//! | 4 | `dropped: u32`, records lost to a full ring | producer |
//! | 64 | `head: u32`, records consumed (wrapping) | consumer (release) |
//! | 128 + 32·(i mod CAPACITY) | record i | producer |
//!
//! Record: `u16 kind, u16 flags, u32 time_ms, i32 a, i32 b, f32 x, f32 y`, 8 bytes reserved.
//! The same constants and a shared golden record are tested on both sides.

use burrow_compositor::{Compositor, ScrollSource};

pub const HEADER: usize = 128;
pub const RECORD: usize = 32;
/// Records in the ring; a power of two.
pub const CAPACITY: u32 = 1024;
pub const RING_BYTES: usize = HEADER + RECORD * CAPACITY as usize;
pub const TAIL_OFFSET: usize = 0;
pub const DROPPED_OFFSET: usize = 4;
pub const HEAD_OFFSET: usize = 64;

/// Record kinds.
pub mod kind {
    pub const KEY: u16 = 1;
    pub const MOTION: u16 = 2;
    pub const BUTTON: u16 = 3;
    pub const AXIS: u16 = 4;
    pub const TOUCH_DOWN: u16 = 5;
    pub const TOUCH_MOTION: u16 = 6;
    pub const TOUCH_UP: u16 = 7;
    pub const TOUCH_FRAME: u16 = 8;
    pub const TOUCH_CANCEL: u16 = 9;
}

/// `flags` of a MOTION record: the pointer is driven by touch (touchpad mode), so the host
/// draws the cursor itself; without it the system pointer (mouse) is showing.
pub const FLAG_SOFTWARE_CURSOR: u16 = 1;

/// One decoded record. Positions and scroll distances are in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputEvent {
    /// Linux evdev code.
    Key {
        code: u32,
        pressed: bool,
        time: u32,
    },
    Motion {
        x: f64,
        y: f64,
        software_cursor: bool,
        time: u32,
    },
    /// Linux button code (`BTN_LEFT` = 0x110).
    Button {
        button: u32,
        pressed: bool,
        time: u32,
    },
    /// Scroll distance; `v120` wheel detents (120 per notch) for `Wheel`.
    Axis {
        dx: f64,
        dy: f64,
        v120: (i32, i32),
        source: ScrollSource,
        time: u32,
    },
    TouchDown {
        id: u32,
        x: f64,
        y: f64,
        time: u32,
    },
    TouchMotion {
        id: u32,
        x: f64,
        y: f64,
        time: u32,
    },
    TouchUp {
        id: u32,
        time: u32,
    },
    TouchFrame,
    TouchCancel,
}

fn u16_at(r: &[u8; RECORD], o: usize) -> u16 {
    u16::from_le_bytes([r[o], r[o + 1]])
}
fn u32_at(r: &[u8; RECORD], o: usize) -> u32 {
    u32::from_le_bytes([r[o], r[o + 1], r[o + 2], r[o + 3]])
}
fn i32_at(r: &[u8; RECORD], o: usize) -> i32 {
    u32_at(r, o) as i32
}
fn f32_at(r: &[u8; RECORD], o: usize) -> f64 {
    f32::from_bits(u32_at(r, o)) as f64
}

/// Decodes one record; `None` for an unknown kind (a newer producer).
pub fn decode(r: &[u8; RECORD]) -> Option<InputEvent> {
    let flags = u16_at(r, 2);
    let time = u32_at(r, 4);
    let (a, b) = (i32_at(r, 8), i32_at(r, 12));
    let (x, y) = (f32_at(r, 16), f32_at(r, 20));
    Some(match u16_at(r, 0) {
        kind::KEY => InputEvent::Key {
            code: a as u32,
            pressed: b != 0,
            time,
        },
        kind::MOTION => InputEvent::Motion {
            x,
            y,
            software_cursor: flags & FLAG_SOFTWARE_CURSOR != 0,
            time,
        },
        kind::BUTTON => InputEvent::Button {
            button: a as u32,
            pressed: b != 0,
            time,
        },
        kind::AXIS => InputEvent::Axis {
            dx: x,
            dy: y,
            v120: (a, b),
            source: match flags {
                1 => ScrollSource::Finger,
                2 => ScrollSource::Continuous,
                _ => ScrollSource::Wheel,
            },
            time,
        },
        kind::TOUCH_DOWN => InputEvent::TouchDown {
            id: a as u32,
            x,
            y,
            time,
        },
        kind::TOUCH_MOTION => InputEvent::TouchMotion {
            id: a as u32,
            x,
            y,
            time,
        },
        kind::TOUCH_UP => InputEvent::TouchUp { id: a as u32, time },
        kind::TOUCH_FRAME => InputEvent::TouchFrame,
        kind::TOUCH_CANCEL => InputEvent::TouchCancel,
        _ => return None,
    })
}

/// The ring's memory as the consumer sees it. The Android implementation reads the shared
/// direct buffer with atomics; tests use plain memory.
pub trait RingMemory {
    /// Producer's position (acquire: the records before it are fully written).
    fn tail(&self) -> u32;
    /// Consumer's position.
    fn head(&self) -> u32;
    /// Publishes the consumer's position (release: those slots may be overwritten).
    fn set_head(&self, head: u32);
    /// Records the producer could not write because the ring was full.
    fn dropped(&self) -> u32;
    /// A copy of record `index` (the slot is `index mod CAPACITY`).
    fn record(&self, index: u32) -> [u8; RECORD];
}

/// Takes every record written so far and calls `f` with each decoded event, in order.
/// Returns how many records were consumed.
pub fn drain(ring: &impl RingMemory, mut f: impl FnMut(InputEvent)) -> u32 {
    let tail = ring.tail();
    let mut head = ring.head();
    let n = tail.wrapping_sub(head);
    if n > CAPACITY {
        // A corrupt header: skip everything rather than read garbage.
        ring.set_head(tail);
        return 0;
    }
    while head != tail {
        if let Some(ev) = decode(&ring.record(head)) {
            f(ev);
        }
        head = head.wrapping_add(1);
    }
    ring.set_head(head);
    n
}

/// What the host should do with its own cursor after a batch.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointerUpdate {
    /// The pointer moved; `Some(true)` if it is touch-driven (draw the software cursor).
    pub moved: Option<bool>,
    /// A direct touch began: the software cursor, if shown, goes away.
    pub touched: bool,
}

/// Feeds one event to the compositor. Returns what it means for the host's cursor.
pub fn apply(c: &mut Compositor, ev: InputEvent, update: &mut PointerUpdate) {
    match ev {
        InputEvent::Key {
            code,
            pressed,
            time,
        } => c.key(code, pressed, time),
        InputEvent::Motion {
            x,
            y,
            software_cursor,
            time,
        } => {
            c.pointer_motion(x, y, time);
            update.moved = Some(software_cursor);
        }
        InputEvent::Button {
            button,
            pressed,
            time,
        } => c.pointer_button(button, pressed, time),
        InputEvent::Axis {
            dx,
            dy,
            v120,
            source,
            time,
        } => {
            let s = c.scale();
            let v = (v120 != (0, 0)).then_some(v120);
            c.pointer_axis(dx / s, dy / s, v, source, time)
        }
        InputEvent::TouchDown { id, x, y, time } => {
            c.touch_down(id, x, y, time);
            update.touched = true;
        }
        InputEvent::TouchMotion { id, x, y, time } => c.touch_motion(id, x, y, time),
        InputEvent::TouchUp { id, time } => c.touch_up(id, time),
        InputEvent::TouchFrame => c.touch_frame(),
        InputEvent::TouchCancel => c.touch_cancel(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// The golden record shared with the Kotlin producer's test (`InputRingTest`): a MOTION
    /// with the software-cursor flag at time 0x01020304, x = 1.5, y = -2.0.
    pub const GOLDEN_MOTION: [u8; RECORD] = [
        2, 0, 1, 0, 4, 3, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0x3f, 0, 0, 0, 0xc0, 0, 0, 0,
        0, 0, 0, 0, 0,
    ];

    struct VecRing {
        tail: Cell<u32>,
        head: Cell<u32>,
        slots: RefCell<Vec<[u8; RECORD]>>,
    }

    impl VecRing {
        fn new() -> Self {
            Self {
                tail: Cell::new(0),
                head: Cell::new(0),
                slots: RefCell::new(vec![[0; RECORD]; CAPACITY as usize]),
            }
        }
        fn push(&self, r: [u8; RECORD]) {
            let t = self.tail.get();
            self.slots.borrow_mut()[(t % CAPACITY) as usize] = r;
            self.tail.set(t.wrapping_add(1));
        }
    }

    impl RingMemory for VecRing {
        fn tail(&self) -> u32 {
            self.tail.get()
        }
        fn head(&self) -> u32 {
            self.head.get()
        }
        fn set_head(&self, head: u32) {
            self.head.set(head)
        }
        fn dropped(&self) -> u32 {
            0
        }
        fn record(&self, index: u32) -> [u8; RECORD] {
            self.slots.borrow()[(index % CAPACITY) as usize]
        }
    }

    fn rec(kind: u16, flags: u16, time: u32, a: i32, b: i32, x: f32, y: f32) -> [u8; RECORD] {
        let mut r = [0u8; RECORD];
        r[0..2].copy_from_slice(&kind.to_le_bytes());
        r[2..4].copy_from_slice(&flags.to_le_bytes());
        r[4..8].copy_from_slice(&time.to_le_bytes());
        r[8..12].copy_from_slice(&a.to_le_bytes());
        r[12..16].copy_from_slice(&b.to_le_bytes());
        r[16..20].copy_from_slice(&x.to_le_bytes());
        r[20..24].copy_from_slice(&y.to_le_bytes());
        r
    }

    #[test]
    fn golden_record_matches_the_kotlin_encoder() {
        assert_eq!(
            rec(
                kind::MOTION,
                FLAG_SOFTWARE_CURSOR,
                0x0102_0304,
                0,
                0,
                1.5,
                -2.0
            ),
            GOLDEN_MOTION
        );
        assert_eq!(
            decode(&GOLDEN_MOTION),
            Some(InputEvent::Motion {
                x: 1.5,
                y: -2.0,
                software_cursor: true,
                time: 0x0102_0304
            })
        );
    }

    #[test]
    fn decodes_every_kind() {
        assert_eq!(
            decode(&rec(kind::KEY, 0, 7, 30, 1, 0.0, 0.0)),
            Some(InputEvent::Key {
                code: 30,
                pressed: true,
                time: 7
            })
        );
        assert_eq!(
            decode(&rec(kind::BUTTON, 0, 7, 0x111, 0, 0.0, 0.0)),
            Some(InputEvent::Button {
                button: 0x111,
                pressed: false,
                time: 7
            })
        );
        assert_eq!(
            decode(&rec(kind::AXIS, 0, 7, 0, -120, 0.0, -25.5)),
            Some(InputEvent::Axis {
                dx: 0.0,
                dy: -25.5,
                v120: (0, -120),
                source: ScrollSource::Wheel,
                time: 7
            })
        );
        assert!(matches!(
            decode(&rec(kind::AXIS, 1, 7, 0, 0, 0.0, 3.0)),
            Some(InputEvent::Axis {
                source: ScrollSource::Finger,
                ..
            })
        ));
        assert_eq!(
            decode(&rec(kind::TOUCH_DOWN, 0, 9, 2, 0, 10.0, 20.0)),
            Some(InputEvent::TouchDown {
                id: 2,
                x: 10.0,
                y: 20.0,
                time: 9
            })
        );
        assert_eq!(
            decode(&rec(kind::TOUCH_MOTION, 0, 9, 2, 0, 11.0, 21.0)),
            Some(InputEvent::TouchMotion {
                id: 2,
                x: 11.0,
                y: 21.0,
                time: 9
            })
        );
        assert_eq!(
            decode(&rec(kind::TOUCH_UP, 0, 9, 2, 0, 0.0, 0.0)),
            Some(InputEvent::TouchUp { id: 2, time: 9 })
        );
        assert_eq!(
            decode(&rec(kind::TOUCH_FRAME, 0, 0, 0, 0, 0.0, 0.0)),
            Some(InputEvent::TouchFrame)
        );
        assert_eq!(
            decode(&rec(kind::TOUCH_CANCEL, 0, 0, 0, 0, 0.0, 0.0)),
            Some(InputEvent::TouchCancel)
        );
        assert_eq!(decode(&rec(99, 0, 0, 0, 0, 0.0, 0.0)), None);
    }

    #[test]
    fn drain_takes_records_in_order_across_the_wrap() {
        let ring = VecRing::new();
        // Start near the u32 wrap and the slot wrap at once.
        ring.tail.set(u32::MAX - 2);
        ring.head.set(u32::MAX - 2);
        for code in 1..=6 {
            ring.push(rec(kind::KEY, 0, 0, code, 1, 0.0, 0.0));
        }
        let mut codes = Vec::new();
        let n = drain(&ring, |ev| {
            if let InputEvent::Key { code, .. } = ev {
                codes.push(code)
            }
        });
        assert_eq!(n, 6);
        assert_eq!(codes, vec![1, 2, 3, 4, 5, 6]);
        assert_eq!(ring.head.get(), ring.tail.get());
        assert_eq!(drain(&ring, |_| panic!("nothing left")), 0);
    }

    #[test]
    fn unknown_records_are_skipped_and_a_corrupt_header_is_not_read() {
        let ring = VecRing::new();
        ring.push(rec(77, 0, 0, 0, 0, 0.0, 0.0));
        ring.push(rec(kind::TOUCH_FRAME, 0, 0, 0, 0, 0.0, 0.0));
        let mut seen = 0;
        assert_eq!(drain(&ring, |_| seen += 1), 2);
        assert_eq!(seen, 1);

        ring.tail.set(ring.head.get().wrapping_add(CAPACITY + 1));
        assert_eq!(drain(&ring, |_| panic!("corrupt")), 0);
        assert_eq!(ring.head.get(), ring.tail.get());
    }
}
