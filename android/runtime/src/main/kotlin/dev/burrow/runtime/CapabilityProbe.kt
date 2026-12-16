package dev.burrow.runtime

import android.app.ActivityManager
import android.content.Context
import android.content.pm.PackageManager
import android.opengl.EGL14
import android.opengl.EGLConfig
import android.opengl.GLES20
import android.os.Build
import android.os.StatFs
import android.system.Os
import android.system.OsConstants
import java.io.File

/**
 * Collects the [CapabilityReport] (SPEC §6.2.1). Runs at first start and on every app update.
 * The AVF test boot (SPIKE-3) and the graphics benchmark arrive in later milestones; their
 * fields report `untested` until then.
 */
class CapabilityProbe(private val context: Context, private val paths: RuntimePaths) {

    fun run(execStrategy: ExecStrategyResult?): CapabilityReport {
        val (vendor, renderer) = glStrings()
        val avf = avf()
        return CapabilityReport(
            device = CapabilityReport.Device(
                manufacturer = Build.MANUFACTURER,
                model = Build.MODEL,
                soc = "${Build.SOC_MANUFACTURER} ${Build.SOC_MODEL}".trim(),
                sdkInt = Build.VERSION.SDK_INT,
                pageSize = Os.sysconf(OsConstants._SC_PAGESIZE),
                kernel = Os.uname().release,
            ),
            cpu = BackendSelector.cpuTopology(cpuCapacities()),
            memoryMb = memoryMb(),
            freeStorageMb = StatFs(paths.filesDir.path).availableBytes / (1024 * 1024),
            gpu = CapabilityReport.Gpu(
                vendor = vendor,
                renderer = renderer,
                vulkanApi = vulkanApi(),
                kgslAccessible = canOpen("/dev/kgsl-3d0"),
            ),
            avf = avf,
            proot = CapabilityReport.Proot(
                execStrategy = when (execStrategy?.strategy) {
                    ExecStrategy.DIRECT -> "A"
                    ExecStrategy.MEMFD -> "B"
                    null -> "untested"
                },
                sigsysPolicyApi = Build.VERSION.SDK_INT.coerceIn(35, 36),
            ),
            selection = BackendSelector.select(avf, vendor),
        )
    }

    private fun cpuCapacities(): List<Int> = readCpuCapacities()

    private fun memoryMb(): Long {
        val am = context.getSystemService(ActivityManager::class.java)
        val info = ActivityManager.MemoryInfo().also { am.getMemoryInfo(it) }
        return info.totalMem / (1024 * 1024)
    }

    private fun canOpen(path: String) = runCatching { File(path).inputStream().close(); true }.getOrDefault(false)

    /** `android.hardware.vulkan.version` is encoded as (major << 22) | (minor << 12). */
    private fun vulkanApi(): String? {
        val f = context.packageManager.systemAvailableFeatures
            .firstOrNull { it.name == PackageManager.FEATURE_VULKAN_HARDWARE_VERSION } ?: return null
        return "${f.version shr 22}.${(f.version shr 12) and 0x3ff}"
    }

    /** GL vendor/renderer from a throwaway 1x1 pbuffer context. */
    private fun glStrings(): Pair<String, String> = runCatching {
        val display = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY)
        val version = IntArray(2)
        check(EGL14.eglInitialize(display, version, 0, version, 1))
        try {
            val configs = arrayOfNulls<EGLConfig>(1)
            val count = IntArray(1)
            val attribs = intArrayOf(
                EGL14.EGL_RENDERABLE_TYPE, EGL14.EGL_OPENGL_ES2_BIT,
                EGL14.EGL_SURFACE_TYPE, EGL14.EGL_PBUFFER_BIT, EGL14.EGL_NONE,
            )
            check(EGL14.eglChooseConfig(display, attribs, 0, configs, 0, 1, count, 0) && count[0] > 0)
            val ctx = EGL14.eglCreateContext(display, configs[0], EGL14.EGL_NO_CONTEXT,
                intArrayOf(EGL14.EGL_CONTEXT_CLIENT_VERSION, 2, EGL14.EGL_NONE), 0)
            val surface = EGL14.eglCreatePbufferSurface(display, configs[0],
                intArrayOf(EGL14.EGL_WIDTH, 1, EGL14.EGL_HEIGHT, 1, EGL14.EGL_NONE), 0)
            try {
                check(EGL14.eglMakeCurrent(display, surface, surface, ctx))
                (GLES20.glGetString(GLES20.GL_VENDOR) ?: "?") to (GLES20.glGetString(GLES20.GL_RENDERER) ?: "?")
            } finally {
                EGL14.eglMakeCurrent(display, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT)
                EGL14.eglDestroySurface(display, surface)
                EGL14.eglDestroyContext(display, ctx)
            }
        } finally {
            EGL14.eglTerminate(display)
        }
    }.getOrDefault("unknown" to "unknown")

    /** AVF is Android 16+ only (ADR-0001); everything is read reflectively, nothing is booted yet. */
    private fun avf(): CapabilityReport.Avf {
        if (Build.VERSION.SDK_INT < 36) return CapabilityReport.Avf(present = false)
        val granted = listOf(
            "android.permission.MANAGE_VIRTUAL_MACHINE",
            "android.permission.USE_CUSTOM_VIRTUAL_MACHINE",
        ).all { context.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }
        return runCatching {
            val cls = Class.forName("android.system.virtualmachine.VirtualMachineManager")
            val mgr = context.getSystemService(cls) ?: return CapabilityReport.Avf(present = false, permissionsGranted = granted)
            val caps = runCatching { cls.getMethod("getCapabilities").invoke(mgr) as Int }.getOrNull()
            CapabilityReport.Avf(
                present = true,
                protectedVm = caps?.let { it and 1 != 0 },
                nonProtectedVm = caps?.let { it and 2 != 0 },
                permissionsGranted = granted,
            )
        }.getOrElse { CapabilityReport.Avf(present = false, permissionsGranted = granted) }
    }
}

/** `cpu_capacity` of each CPU (index = CPU number); all 1024 when the kernel does not expose it. */
fun readCpuCapacities(): List<Int> {
    val n = Runtime.getRuntime().availableProcessors()
    return (0 until n).mapNotNull { i ->
        runCatching { File("/sys/devices/system/cpu/cpu$i/cpu_capacity").readText().trim().toInt() }.getOrNull()
    }.takeIf { it.size == n } ?: List(n) { 1024 }
}
