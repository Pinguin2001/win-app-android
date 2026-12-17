package dev.burrow.runtime

/**
 * The graphics tier asked of the guest (SPEC §6.7). session-start uses G1 only after checking
 * that Zink really runs on Turnip, and falls back to S otherwise (ADR-0014).
 */
enum class GpuTier {
    /** KWin composites on the CPU (llvmpipe); apps render on the CPU. */
    S,
    /** KWin and GL/Vulkan apps on the GPU (Turnip over KGSL + Zink); frames reach the host as shm. */
    G1;

    companion object {
        const val PREF_KEY = "graphics"
        const val PREF_DEFAULT = "auto"
        val PREF_CHOICES = listOf("auto" to "Automatic", "gpu" to "GPU", "software" to "Software")

        /** The tier for the user's choice [pref]; "auto" takes the probe's [detected] tier. */
        fun resolve(pref: String?, detected: String?): GpuTier = when (pref) {
            "gpu" -> G1
            "software" -> S
            else -> if (detected == G1.name) G1 else S
        }
    }
}
