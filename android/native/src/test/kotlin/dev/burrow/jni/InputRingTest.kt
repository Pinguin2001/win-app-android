package dev.burrow.jni

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.ByteOrder

class InputRingTest {
    private fun record(ring: InputRing, index: Int): ByteArray {
        val b = ring.buffer.duplicate()
        b.position(InputRing.HEADER + index * InputRing.RECORD)
        return ByteArray(InputRing.RECORD).also { b.get(it) }
    }

    /** The golden record of `burrow-android/src/input.rs` (`GOLDEN_MOTION`). */
    @Test
    fun motionRecordMatchesTheRustDecoder() {
        val ring = InputRing()
        ring.motion(1.5f, -2.0f, softwareCursor = true, time = 0x01020304)
        val golden = byteArrayOf(
            2, 0, 1, 0, 4, 3, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xc0.toByte(), 0x3f, 0, 0, 0, 0xc0.toByte(),
            0, 0, 0, 0, 0, 0, 0, 0,
        )
        assertArrayEquals(golden, record(ring, 0))
        assertEquals(1, ring.buffer.order(ByteOrder.LITTLE_ENDIAN).getInt(InputRing.TAIL))
    }

    @Test
    fun flushReportsNewRecordsOnce() {
        val ring = InputRing()
        assertFalse(ring.flush())
        ring.key(30, true, 1)
        ring.key(30, false, 2)
        assertTrue(ring.flush())
        assertFalse(ring.flush())
        assertEquals(2, ring.buffer.getInt(InputRing.TAIL))
    }

    @Test
    fun aFullRingDropsAndCountsInsteadOfOverwriting() {
        val ring = InputRing()
        repeat(InputRing.CAPACITY) { ring.key(it, true, it) }
        ring.key(999, true, 0)
        assertEquals(1, ring.droppedCount)
        assertEquals(1, ring.buffer.getInt(InputRing.DROPPED))
        assertEquals(InputRing.CAPACITY, ring.buffer.getInt(InputRing.TAIL))
        // The oldest record is intact.
        assertEquals(0, ring.buffer.getInt(InputRing.HEADER + 8))
        // The consumer catches up: there is room again, and slot 0 is reused.
        ring.buffer.putInt(InputRing.HEAD, InputRing.CAPACITY)
        ring.key(1000, true, 0)
        assertEquals(1000, ring.buffer.getInt(InputRing.HEADER + 8))
    }
}
