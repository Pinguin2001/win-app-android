package dev.burrow.jni

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class CursorWireTest {
    /** The golden header of `burrow-android/src/cursor_wire.rs` (`image_header_and_pixels`). */
    @Test
    fun decodesTheRustImageHeader() {
        val b = CursorWire.allocate()
        val header = intArrayOf(3, 2, 1, 4, 2, 1, 0, 0)
        header.forEachIndexed { i, v -> b.putInt(i * 4, v) }
        byteArrayOf(1, 2, 3, 4, 5, 6, 7, 8).forEachIndexed { i, v -> b.put(CursorWire.PIXELS + i, v) }
        val c = CursorWire.decode(CursorWire.IMAGE, b) as CursorFrame.Image
        assertEquals(listOf(2, 1, 4, 2, 1, 0), listOf(c.width, c.height, c.sizeW, c.sizeH, c.hotX, c.hotY))
        assertEquals(8, c.pixels.remaining())
        assertEquals(5.toByte(), c.pixels.get(4))
    }

    @Test
    fun decodesNamesHiddenAndNone() {
        val b = CursorWire.allocate()
        b.putInt(28, 4)
        "text".toByteArray().forEachIndexed { i, v -> b.put(32 + i, v) }
        assertEquals(CursorFrame.Named("text"), CursorWire.decode(CursorWire.NAMED, b))
        assertEquals(CursorFrame.Hidden, CursorWire.decode(CursorWire.HIDDEN, b))
        assertNull(CursorWire.decode(CursorWire.NONE, b))
    }
}
