package dev.burrow.runtime

import org.junit.Assert.assertEquals
import org.junit.Test

class LogBufferTest {
    @Test
    fun keepsTheNewestLinesInOrder() {
        var t = 0L
        val mirrored = mutableListOf<String>()
        val b = LogBuffer(capacity = 3, clock = { t++ }, mirror = { mirrored += it.text })
        for (i in 1..5) b.append(LogSource.GUEST, "line $i")
        assertEquals(listOf("line 3", "line 4", "line 5"), b.lines.value.map { it.text })
        assertEquals(listOf(2L, 3L, 4L), b.lines.value.map { it.seq })
        assertEquals(5, mirrored.size)
    }

    @Test
    fun exportsFilteredBySource() {
        val b = LogBuffer(clock = { 7 })
        b.append(LogSource.HOST, "h")
        b.append(LogSource.GUEST, "g")
        assertEquals("7 GUEST g", b.export(setOf(LogSource.GUEST)))
        b.clear()
        assertEquals(emptyList<LogLine>(), b.lines.value)
    }
}
