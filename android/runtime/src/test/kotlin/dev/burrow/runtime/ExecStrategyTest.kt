package dev.burrow.runtime

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ExecStrategyTest {
    @Test
    fun directWhenItWorksElseMemfd() {
        assertEquals(ExecStrategy.DIRECT, ExecStrategyProbe.decide(true, null, "fp", 1, "img").strategy)
        assertEquals(ExecStrategy.MEMFD, ExecStrategyProbe.decide(false, true, "fp", 1, "img").strategy)
        // B is the guaranteed fallback (SPEC §6.3): never "unsupported".
        assertEquals(ExecStrategy.MEMFD, ExecStrategyProbe.decide(false, false, "fp", 1, "img").strategy)
    }

    @Test
    fun passNeedsExitZeroAndTheMarker() {
        assertTrue(ExecStrategyProbe.passed(ExecResult(0, "x\n${ExecStrategyProbe.MARKER}\n", 1, false)))
        assertFalse(ExecStrategyProbe.passed(ExecResult(0, "no marker", 1, false)))
        assertFalse(ExecStrategyProbe.passed(ExecResult(1, ExecStrategyProbe.MARKER, 1, false)))
        assertFalse(ExecStrategyProbe.passed(ExecResult(0, ExecStrategyProbe.MARKER, 1, true)))
    }
}
