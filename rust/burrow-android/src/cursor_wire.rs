//! The cursor as `BurrowDisplay.takeCursor` hands it to Kotlin (`dev.burrow.jni.CursorWire`),
//! which turns it into a `PointerIcon` (SPEC §6.8 Cursor).

use burrow_compositor::Cursor;

/// Cursor kinds returned by `takeCursor`.
pub const CURSOR_NONE: i32 = 0;
pub const CURSOR_HIDDEN: i32 = 1;
pub const CURSOR_NAMED: i32 = 2;
pub const CURSOR_IMAGE: i32 = 3;
/// Bytes before the pixels in `takeCursor`'s buffer.
pub const CURSOR_HEADER: usize = 128;

/// Writes `cursor` into `out`: eight little-endian i32 (kind, buffer width, height, on-screen
/// width, height, hotspot x, y, name length), the name at 32, RGBA pixels at 128.
pub fn encode_cursor(cursor: &Cursor, out: &mut [u8]) -> i32 {
    let mut ints = [0i32; 8];
    let kind = match cursor {
        Cursor::Hidden => CURSOR_HIDDEN,
        Cursor::Named(name) => {
            let n = name.len().min(CURSOR_HEADER - 32);
            out[32..32 + n].copy_from_slice(&name.as_bytes()[..n]);
            ints[7] = n as i32;
            CURSOR_NAMED
        }
        Cursor::Image(i) => {
            let len = i.rgba.len();
            if out.len() < CURSOR_HEADER + len {
                return CURSOR_NONE;
            }
            out[CURSOR_HEADER..CURSOR_HEADER + len].copy_from_slice(&i.rgba);
            ints[1..7].copy_from_slice(&[
                i.width,
                i.height,
                i.size.0,
                i.size.1,
                i.hotspot.0,
                i.hotspot.1,
            ]);
            CURSOR_IMAGE
        }
    };
    ints[0] = kind;
    for (k, v) in ints.iter().enumerate() {
        out[k * 4..k * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    kind
}

#[cfg(test)]
mod tests {
    use super::*;
    use burrow_compositor::CursorImage;

    #[test]
    fn image_header_and_pixels() {
        let mut out = vec![0u8; CURSOR_HEADER + 8];
        let c = Cursor::Image(CursorImage {
            width: 2,
            height: 1,
            rgba: vec![1, 2, 3, 4, 5, 6, 7, 8],
            size: (4, 2),
            hotspot: (1, 0),
        });
        assert_eq!(encode_cursor(&c, &mut out), CURSOR_IMAGE);
        // The golden header shared with CursorWireTest.
        assert_eq!(
            &out[..32],
            &[
                3, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 4, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0,
                0, 0, 0, 0
            ]
        );
        assert_eq!(&out[CURSOR_HEADER..], &[1, 2, 3, 4, 5, 6, 7, 8]);
        // Too small a buffer: nothing.
        assert_eq!(
            encode_cursor(&c, &mut [0u8; CURSOR_HEADER + 7]),
            CURSOR_NONE
        );
    }

    #[test]
    fn named_and_hidden() {
        let mut out = vec![0u8; CURSOR_HEADER];
        assert_eq!(
            encode_cursor(&Cursor::Named("text"), &mut out),
            CURSOR_NAMED
        );
        assert_eq!(&out[28..32], &[4, 0, 0, 0]);
        assert_eq!(&out[32..36], b"text");
        assert_eq!(encode_cursor(&Cursor::Hidden, &mut out), CURSOR_HIDDEN);
        assert_eq!(&out[..4], &[1, 0, 0, 0]);
    }
}
