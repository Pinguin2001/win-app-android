package dev.burrow.runtime

import org.junit.Assert.assertEquals
import org.junit.Test

class BackendSelectorTest {
    private val qcom = "Qualcomm"

    @Test
    fun prootUnlessAvfIsFullyAvailable() {
        assertEquals("proot", BackendSelector.select(CapabilityReport.Avf(present = false), qcom).backend)
        assertEquals("proot", BackendSelector.select(CapabilityReport.Avf(present = true, permissionsGranted = false), qcom).backend)
        val untested = BackendSelector.select(CapabilityReport.Avf(present = true, permissionsGranted = true), qcom)
        assertEquals("proot", untested.backend)
        assertEquals("AVF custom-image test boot untested", untested.backendReason)
        val ok = CapabilityReport.Avf(present = true, permissionsGranted = true, customImageBoot = "ok")
        assertEquals("avf", BackendSelector.select(ok, "ARM").backend)
    }

    @Test
    fun tierIsSWithAPerGpuReason() {
        val s = BackendSelector.select(CapabilityReport.Avf(present = false), qcom)
        assertEquals("S", s.graphicsTier)
        assertEquals("Tier S until G2 on Adreno lands (M5)", s.tierReason)
        assertEquals("Tier S until G1 on Venus lands (M9)", BackendSelector.select(CapabilityReport.Avf(present = false), "ARM").tierReason)
    }

    @Test
    fun cpuTopologyFromCapacities() {
        // Snapdragon 8 Gen 2: 1 prime, 4 performance, 3 efficiency.
        assertEquals(CapabilityReport.Cpu(8, 1, 4, 3), BackendSelector.cpuTopology(listOf(325, 325, 325, 825, 825, 825, 825, 1024)))
        assertEquals(CapabilityReport.Cpu(4, 4, 0, 0), BackendSelector.cpuTopology(List(4) { 1024 }))
        assertEquals(CapabilityReport.Cpu(0, 0, 0, 0), BackendSelector.cpuTopology(emptyList()))
    }
}
