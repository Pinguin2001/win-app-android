package dev.burrow.runtime

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** SPEC Appendix C. Fields the probe cannot know yet stay at their documented defaults. */
@Serializable
data class CapabilityReport(
    val schema: Int = 1,
    val device: Device,
    val cpu: Cpu,
    val memoryMb: Long,
    val freeStorageMb: Long,
    val gpu: Gpu,
    val avf: Avf,
    val proot: Proot,
    val selection: Selection,
) {
    @Serializable
    data class Device(val manufacturer: String, val model: String, val soc: String, val sdkInt: Int, val pageSize: Long, val kernel: String)

    @Serializable
    data class Cpu(val cores: Int, val big: Int, val mid: Int, val little: Int)

    @Serializable
    data class Gpu(val vendor: String, val renderer: String, val vulkanApi: String?, val kgslAccessible: Boolean)

    @Serializable
    data class Avf(
        val present: Boolean,
        val protectedVm: Boolean? = null,
        val nonProtectedVm: Boolean? = null,
        val permissionsGranted: Boolean = false,
        /** `untested`, `ok` or `failed` (test boot, SPIKE-3; M8). */
        val customImageBoot: String = "untested",
        val virtioGpu: String = "unknown",
    )

    @Serializable
    data class Proot(val execStrategy: String, val translationTier: String = "T0", val sigsysPolicyApi: Int)

    @Serializable
    data class Selection(val backend: String, val backendReason: String, val graphicsTier: String, val tierReason: String)

    fun toJson(): String = PRETTY.encodeToString(serializer(), this)

    companion object {
        private val PRETTY = Json { prettyPrint = true; encodeDefaults = true }
    }
}

/** SPEC §6.2.1 selection rule, plus the M1 tier rule of §6.7. Pure, unit-tested. */
object BackendSelector {
    fun select(avf: CapabilityReport.Avf, gpuVendor: String, kgslAccessible: Boolean = false): CapabilityReport.Selection {
        val (backend, reason) = when {
            !avf.present -> "proot" to "AVF not available on this device or Android version"
            !avf.permissionsGranted -> "proot" to "AVF permissions not granted (adb steps in onboarding)"
            avf.customImageBoot != "ok" -> "proot" to "AVF custom-image test boot ${avf.customImageBoot}"
            else -> "avf" to "AVF available and test boot passed"
        }
        val adreno = gpuVendor.contains("Qualcomm", ignoreCase = true)
        val (tier, tierReason) = when {
            backend == "avf" -> "S" to "Tier S inside the VM until virtio-gpu (SPIKE-4)"
            adreno && kgslAccessible -> "G1" to "Adreno through KGSL: Turnip + Zink (G1, ADR-0014); checked again at session start"
            adreno -> "S" to "Tier S: /dev/kgsl-3d0 cannot be opened"
            else -> "S" to "Tier S until G1 on Venus lands (M9)"
        }
        return CapabilityReport.Selection(backend, reason, tier, tierReason)
    }

    /** CPU clusters from `cpu_capacity` values: the top capacity is "big", the bottom "little". */
    fun cpuTopology(capacities: List<Int>): CapabilityReport.Cpu {
        if (capacities.isEmpty()) return CapabilityReport.Cpu(0, 0, 0, 0)
        val max = capacities.max()
        val min = capacities.min()
        val big = capacities.count { it == max }
        val little = if (min == max) 0 else capacities.count { it == min }
        return CapabilityReport.Cpu(capacities.size, big, capacities.size - big - little, little)
    }
}
