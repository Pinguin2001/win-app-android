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
    fun tierIsG1OnAdrenoWithKgslUnderProot() {
        val noAvf = CapabilityReport.Avf(present = false)
        assertEquals("G1", BackendSelector.select(noAvf, qcom, kgslAccessible = true).graphicsTier)
        val noKgsl = BackendSelector.select(noAvf, qcom, kgslAccessible = false)
        assertEquals("S", noKgsl.graphicsTier)
        assertEquals("Tier S: /dev/kgsl-3d0 cannot be opened", noKgsl.tierReason)
        assertEquals("Tier S until G1 on Venus lands (M9)", BackendSelector.select(noAvf, "ARM").tierReason)
        val avf = CapabilityReport.Avf(present = true, permissionsGranted = true, customImageBoot = "ok")
        assertEquals("S", BackendSelector.select(avf, qcom, kgslAccessible = true).graphicsTier)
    }

    @Test
    fun cpuTopologyFromCapacities() {
        // Snapdragon 8 Gen 2: 1 prime, 4 performance, 3 efficiency.
        assertEquals(CapabilityReport.Cpu(8, 1, 4, 3), BackendSelector.cpuTopology(listOf(325, 325, 325, 825, 825, 825, 825, 1024)))
        assertEquals(CapabilityReport.Cpu(4, 4, 0, 0), BackendSelector.cpuTopology(List(4) { 1024 }))
        assertEquals(CapabilityReport.Cpu(0, 0, 0, 0), BackendSelector.cpuTopology(emptyList()))
    }
}
