package dev.burrow.runtime

import org.junit.Assert.assertEquals
import org.junit.Test

class PhantomLimitTest {
    @Test fun onlyAnExplicitFalseTurnsTheLimitOff() {
        assertEquals(PhantomLimit.OFF, PhantomLimit.of("false"))
        assertEquals(PhantomLimit.OFF, PhantomLimit.of(" FALSE\n"))
        assertEquals(PhantomLimit.OFF, PhantomLimit.of("0"))
        assertEquals(PhantomLimit.ON, PhantomLimit.of(null))      // Android's default
        assertEquals(PhantomLimit.ON, PhantomLimit.of("true"))
        assertEquals(PhantomLimit.ON, PhantomLimit.of("1"))
        assertEquals(PhantomLimit.ON, PhantomLimit.of("garbage"))
    }

    @Test fun theAdbCommandSetsTheSettingOff() {
        assertEquals("adb shell settings put global settings_enable_monitor_phantom_procs false", PhantomLimit.ADB_COMMAND)
    }
}
