//! Read access to client `wl_shm` pools. This is the FFI boundary of the crate: the pool is
//! memory shared with another process, mapped by Smithay.
#![allow(unsafe_code)]

use smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer;
use smithay::utils::{Buffer as BufferCoords, Rectangle};
use smithay::wayland::shm::with_buffer_contents;

use crate::scene::ShmContent;

/// Calls `f` with the pixels of `buffer`. `None` if it is not an shm buffer, or if the pool is
/// too small for the buffer it claims to hold (the client is then sent a protocol error).
pub(crate) fn with_content<T>(
    buffer: &WlBuffer,
    damage: &[Rectangle<i32, BufferCoords>],
    f: impl FnOnce(ShmContent<'_>) -> T,
) -> Option<T> {
    with_buffer_contents(buffer, |ptr, len, data| {
        let offset = usize::try_from(data.offset).ok()?;
        let size = usize::try_from(data.stride)
            .ok()?
            .checked_mul(usize::try_from(data.height).ok()?)?;
        if data.width <= 0 || data.stride < data.width * 4 || offset.checked_add(size)? > len {
            return None;
        }
        // SAFETY: Smithay keeps the pool mapped (`ptr..ptr + len`) for the whole closure, and
        // `offset + size <= len` was checked above. A truncated backing file raises SIGBUS,
        // which Smithay's pool handler turns into an error instead of a crash. The client may
        // write the memory while we read it; the bytes are only ever copied as plain pixels,
        // so a racing write shows up as tearing, never as an invalid value.
        let pixels = unsafe { std::slice::from_raw_parts(ptr.add(offset), size) };
        Some(f(ShmContent {
            data: pixels,
            width: data.width,
            height: data.height,
            stride: data.stride,
            format: data.format,
            damage,
        }))
    })
    .ok()
    .flatten()
}
