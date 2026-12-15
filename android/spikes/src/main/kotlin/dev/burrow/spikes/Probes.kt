package dev.burrow.spikes

import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
import android.system.Os
import android.system.OsConstants
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.TimeUnit
import java.util.zip.GZIPInputStream

/**
 * M0 on-device probes (SPIKE-1, 2, 3/4, 5, 10, 11 device part). Plain class, no UI:
 * every probe appends a JSON object to [results] and streams progress through [log].
 */
class Probes(private val ctx: Context, private val log: (String) -> Unit) {
    val results = JSONObject()
    private val nativeDir = ctx.applicationInfo.nativeLibraryDir
    private val proot = "$nativeDir/libproot.so"
    private val loader = "$nativeDir/libproot-loader.so"
    private val rootfs = File(ctx.filesDir, "rootfs")
    private val prootTmp = File(ctx.cacheDir, "proot-tmp")
    private val guestLibc = "/usr/lib/aarch64-linux-gnu/libc.so.6"

    data class ExecResult(val exit: Int, val output: String, val millis: Long, val timedOut: Boolean)

    private fun run(cmd: List<String>, env: Map<String, String> = emptyMap(), timeoutSec: Long = 120): ExecResult {
        val t0 = System.nanoTime()
        val pb = ProcessBuilder(cmd).redirectErrorStream(true)
        pb.environment().putAll(env)
        val p = pb.start()
        val out = StringBuilder()
        val reader = Thread { p.inputStream.bufferedReader().forEachLine { synchronized(out) { out.appendLine(it) } } }
        reader.start()
        val finished = p.waitFor(timeoutSec, TimeUnit.SECONDS)
        if (!finished) p.destroyForcibly()
        reader.join(2000)
        val ms = (System.nanoTime() - t0) / 1_000_000
        return ExecResult(if (finished) p.exitValue() else -1, synchronized(out) { out.toString() }, ms, !finished)
    }

    private fun prootEnv(strategyB: Boolean, extra: Map<String, String> = emptyMap()): Map<String, String> {
        prootTmp.mkdirs()
        val env = mutableMapOf(
            "PROOT_LOADER" to loader,
            "PROOT_TMP_DIR" to prootTmp.path,
            "PATH" to "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
            "HOME" to "/root",
            "LANG" to "C.UTF-8",
            "TMPDIR" to "/tmp",
        )
        if (strategyB) env["PROOT_BURROW_EXEC_MEMFD"] = "1"
        env.putAll(extra)
        return env
    }

    private fun prootCmd(guest: List<String>, options: List<String> = emptyList(), prefix: List<String> = emptyList()) =
        prefix + listOf(proot, "--kill-on-exit") + options +
            listOf("-r", rootfs.path, "-b", "/dev", "-b", "/proc", "-b", "/sys", "-w", "/root") + guest

    private fun record(key: String, r: ExecResult, extra: JSONObject = JSONObject()): JSONObject {
        extra.put("exit", r.exit).put("millis", r.millis).put("timedOut", r.timedOut)
        extra.put("output", r.output.takeLast(60_000))
        results.put(key, extra)
        log("$key: exit=${r.exit} ${r.millis} ms${if (r.timedOut) " TIMEOUT" else ""}")
        return extra
    }

    // ---------------------------------------------------------------- device / capability report
    fun deviceInfo() {
        val o = JSONObject()
        o.put("manufacturer", Build.MANUFACTURER).put("model", Build.MODEL).put("device", Build.DEVICE)
        o.put("socManufacturer", Build.SOC_MANUFACTURER).put("socModel", Build.SOC_MODEL).put("hardware", Build.HARDWARE)
        o.put("sdkInt", Build.VERSION.SDK_INT).put("release", Build.VERSION.RELEASE).put("incremental", Build.VERSION.INCREMENTAL)
        o.put("kernel", Os.uname().release).put("pageSize", Os.sysconf(OsConstants._SC_PAGESIZE))
        o.put("cpus", Runtime.getRuntime().availableProcessors())
        val freqs = JSONArray()
        for (i in 0 until Runtime.getRuntime().availableProcessors()) {
            freqs.put(File("/sys/devices/system/cpu/cpu$i/cpufreq/cpuinfo_max_freq").let { if (it.canRead()) it.readText().trim() else "?" })
        }
        o.put("cpuMaxFreqKHz", freqs)
        o.put("seccomp", File("/proc/self/status").readLines().firstOrNull { it.startsWith("Seccomp:") } ?: "?")
        for (dev in listOf("/dev/kgsl-3d0", "/dev/mali0", "/dev/kvm", "/dev/dri/renderD128")) {
            val f = File(dev)
            val openable = runCatching { f.inputStream().close(); true }.getOrElse { false }
            o.put(dev, JSONObject().put("exists", f.exists()).put("openRead", openable))
        }
        val pm = ctx.packageManager
        o.put("vulkan_1_3", pm.hasSystemFeature(PackageManager.FEATURE_VULKAN_HARDWARE_VERSION, 0x403000))
        o.put("phantomProcsSetting", Settings.Global.getString(ctx.contentResolver, "settings_enable_monitor_phantom_procs") ?: JSONObject.NULL)
        o.put("samsungDex", samsungDexState(ctx))
        results.put("device", o)
        log("device: ${Build.MANUFACTURER} ${Build.MODEL}, API ${Build.VERSION.SDK_INT}, kernel ${Os.uname().release}, page ${o.get("pageSize")}")
    }

    // ---------------------------------------------------------------- test rootfs
    fun extractRootfs() {
        if (File(rootfs, "bin/sh").exists() || File(rootfs, "usr/bin/sh").exists()) {
            log("rootfs: already extracted")
        } else {
            rootfs.mkdirs()
            val tar = File(ctx.cacheDir, "rootfs.tar")
            log("rootfs: copying test rootfs…")
            // AGP unpacks .gz assets at build time; accept either form.
            val names = ctx.assets.list("").orEmpty()
            val input = if ("test-rootfs-arm64.tar" in names) ctx.assets.open("test-rootfs-arm64.tar")
            else GZIPInputStream(ctx.assets.open("test-rootfs-arm64.tar.gz"))
            input.use { src -> tar.outputStream().use { src.copyTo(it) } }
            log("rootfs: extracting with toybox tar…")
            val r = run(listOf("/system/bin/tar", "-xf", tar.path, "-C", rootfs.path), timeoutSec = 600)
            tar.delete()
            record("rootfs_extract", r)
        }
        // Guest test binaries, read-only + executable (what Android 14+ expects of loaded code).
        val dir = File(rootfs, "opt/burrow-tests").apply { mkdirs() }
        for (name in ctx.assets.list("guest").orEmpty()) {
            val f = File(dir, name)
            f.setWritable(true)
            ctx.assets.open("guest/$name").use { input -> f.outputStream().use { input.copyTo(it) } }
            Os.chmod(f.path, "555".toInt(8))
        }
        results.put("rootfs", JSONObject().put("path", rootfs.path).put("hasShell", File(rootfs, "usr/bin/sh").exists()))
    }

    // ---------------------------------------------------------------- SPIKE-1
    fun execProbe() {
        for ((label, b) in listOf("A" to false, "B" to true)) {
            val r = run(prootCmd(listOf("/opt/burrow-tests/exec-probe")), prootEnv(b))
            record("spike1_exec_strategy_$label", r, JSONObject().put("pass", r.exit == 0))
            val sh = run(prootCmd(listOf("/bin/sh", "-c", "for i in 1 2 3 4 5 6 7 8 9 10; do /bin/true; done; echo ok")), prootEnv(b))
            record("spike1_exec_loop_$label", sh, JSONObject().put("pass", sh.exit == 0 && sh.output.contains("ok")))
        }
    }

    /** The strategy later probes use: A if it passed, else B. */
    private fun strategyB(): Boolean =
        results.optJSONObject("spike1_exec_strategy_A")?.optBoolean("pass") != true

    // ---------------------------------------------------------------- SPIKE-2
    fun sigsysProbe() {
        val b = strategyB()
        for ((label, opts) in listOf("plain" to emptyList(), "session" to listOf("-0", "--sysvipc"))) {
            val r = run(prootCmd(listOf("/opt/burrow-tests/sigsys-probe"), opts), prootEnv(b, mapOf("BURROW_SIGSYS_LOG" to "1")), 600)
            // exit 0 = all handled, 3 = only signal deferral findings, 1 = SIGSYS/other deaths
            record("spike2_sigsys_$label", r, JSONObject().put("strategyB", b).put("pass", r.exit == 0 || r.exit == 3))
        }
    }

    // ---------------------------------------------------------------- SPIKE-10
    fun t1Bench() {
        val bench = "$nativeDir/libunotif-bench.so"
        record("spike10_probe", run(listOf(bench, "probe")))
        val hostPath = File(rootfs, guestLibc.removePrefix("/")).path
        val n = "20000"
        val bigCpu = Runtime.getRuntime().availableProcessors() - 1
        val mask = Integer.toHexString(1 shl bigCpu)
        val taskset = listOf("/system/bin/taskset", mask)
        val b = strategyB()
        val runs = listOf(
            "native" to Pair(listOf(bench, "native", n, hostPath), emptyMap()),
            "t1" to Pair(listOf(bench, "t1", n, guestLibc), mapOf("BENCH_ROOT" to rootfs.path)),
            "t1_sync" to Pair(listOf(bench, "t1", n, guestLibc), mapOf("BENCH_ROOT" to rootfs.path, "BENCH_SYNC" to "1")),
            "t1_pinned" to Pair(taskset + listOf(bench, "t1", n, guestLibc), mapOf("BENCH_ROOT" to rootfs.path)),
        )
        for ((label, cmdEnv) in runs) record("spike10_$label", run(cmdEnv.first, cmdEnv.second, 300))
        val guestBench = listOf("/opt/burrow-tests/unotif-bench", "native", n, guestLibc)
        record("spike10_t0_proot", run(prootCmd(guestBench), prootEnv(b, mapOf("BENCH_LABEL" to "t0-proot")), 300))
        record("spike10_t0_proot_pinned", run(prootCmd(guestBench, prefix = taskset), prootEnv(b, mapOf("BENCH_LABEL" to "t0-proot-pinned")), 300))
    }

    // ---------------------------------------------------------------- SPIKE-3 / 4
    fun avf() {
        val o = JSONObject().put("sdkInt", Build.VERSION.SDK_INT)
        for (perm in listOf("android.permission.MANAGE_VIRTUAL_MACHINE", "android.permission.USE_CUSTOM_VIRTUAL_MACHINE")) {
            o.put(perm.substringAfterLast('.'), ctx.checkSelfPermission(perm) == PackageManager.PERMISSION_GRANTED)
        }
        for (prop in listOf("ro.boot.hypervisor.vm.supported", "ro.boot.hypervisor.protected_vm.supported", "ro.boot.hypervisor.version")) {
            o.put(prop, run(listOf("/system/bin/getprop", prop), timeoutSec = 10).output.trim())
        }
        o.put("apexVirtPresent", File("/apex/com.android.virt").exists())
        for (pkg in listOf("com.android.virtualization.terminal", "com.google.android.virtualization.terminal")) {
            o.put("terminalApp:$pkg", runCatching { ctx.packageManager.getPackageInfo(pkg, 0); true }.getOrElse { false })
        }
        try {
            val mgrClass = Class.forName("android.system.virtualmachine.VirtualMachineManager")
            val mgr = ctx.getSystemService(mgrClass)
            o.put("managerService", mgr != null)
            if (mgr != null) {
                o.put("capabilities", runCatching { mgrClass.getMethod("getCapabilities").invoke(mgr) }.getOrElse { it.toString() })
            }
            val builder = Class.forName("android.system.virtualmachine.VirtualMachineConfig\$Builder")
            o.put("configBuilderMethods", JSONArray(builder.methods.map { it.name }.distinct().sorted()))
            val custom = runCatching { Class.forName("android.system.virtualmachine.VirtualMachineCustomImageConfig") }
            o.put("customImageConfigClass", custom.isSuccess)
            custom.getOrNull()?.let { c -> o.put("customImageConfigMethods", JSONArray(c.methods.map { it.name }.distinct().sorted())) }
        } catch (t: Throwable) {
            o.put("error", t.toString())
        }
        results.put("spike3_avf", o)
        log("avf: ${o.toString().take(300)}")
    }

    fun runAll() {
        deviceInfo()
        extractRootfs()
        execProbe()
        sigsysProbe()
        t1Bench()
        avf()
        log("done. Save or share the results.")
    }

    companion object {
        /** Samsung's documented DeX detection: Configuration.semDesktopModeEnabled == SEM_DESKTOP_MODE_ENABLED. */
        fun samsungDexState(ctx: Context): Any = runCatching {
            val cfg = ctx.resources.configuration
            val c = cfg.javaClass
            val enabled = c.getField("SEM_DESKTOP_MODE_ENABLED").getInt(c)
            c.getField("semDesktopModeEnabled").getInt(cfg) == enabled
        }.getOrElse { "n/a" }
    }
}
