//! Pixel row kernels of the damage copy (SPEC §6.6). Shared with `burrow-bench ahb`
//! (included there by path), so the bench measures exactly the code the presenter runs.

/// Copies one row of 4-byte pixels, swapping bytes 0 and 2 (BGRA ↔ RGBA) if `swap_rb`.
/// `src` and `dst` must have the same length, a multiple of 4.
pub fn copy_row(src: &[u8], dst: &mut [u8], swap_rb: bool) {
    if !swap_rb {
        dst.copy_from_slice(src);
        return;
    }
    // On whole little-endian words, 4 bytes at a time without bounds checks: the compiler
    // vectorises this (NEON on arm64; memcpy speed on x86_64 where the byte-wise swap was
    // 1.7× slower, see `burrow-bench ahb`).
    let (src, _) = src.as_chunks::<4>();
    let (dst, _) = dst.as_chunks_mut::<4>();
    for (s, d) in src.iter().zip(dst.iter_mut()) {
        let p = u32::from_le_bytes(*s);
        *d = ((p & 0xff00_ff00) | ((p >> 16) & 0xff) | ((p & 0xff) << 16)).to_le_bytes();
    }
}

#[cfg(test)]
mod tests {
    use super::copy_row;

    #[test]
    fn swaps_red_and_blue_only() {
        let src = [1u8, 2, 3, 4, 5, 6, 7, 8];
        let mut dst = [0u8; 8];
        copy_row(&src, &mut dst, true);
        assert_eq!(dst, [3, 2, 1, 4, 7, 6, 5, 8]);
        copy_row(&src, &mut dst, false);
        assert_eq!(dst, src);
    }
}
