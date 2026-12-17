package dev.burrow.runtime

import org.junit.Assert.assertEquals
import org.junit.Test

class GpuTierTest {
    @Test fun autoFollowsTheProbeAndTheUserCanOverride() {
        assertEquals(GpuTier.G1, GpuTier.resolve("auto", "G1"))
        assertEquals(GpuTier.S, GpuTier.resolve("auto", "S"))
        assertEquals(GpuTier.S, GpuTier.resolve(null, null))
        assertEquals(GpuTier.G1, GpuTier.resolve("gpu", "S"))
        assertEquals(GpuTier.S, GpuTier.resolve("software", "G1"))
    }

    @Test fun theTierGoesToTheGuest() {
        val env = DesktopSession.guestEnv(Shell.DESKTOP, java.util.Locale.GERMANY, "Europe/Berlin", 4, tier = GpuTier.G1)
        assertEquals("G1", env["BURROW_GPU_TIER"])
        assertEquals("S", DesktopSession.guestEnv(Shell.DESKTOP, java.util.Locale.GERMANY, "Europe/Berlin", 4)["BURROW_GPU_TIER"])
    }
}
