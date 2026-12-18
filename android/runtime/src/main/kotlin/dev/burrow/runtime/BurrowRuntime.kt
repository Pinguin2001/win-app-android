package dev.burrow.runtime

import android.content.Context
import android.os.Build
import android.os.SystemClock
import dev.burrow.jni.BurrowSession
import android.util.Log
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.coroutines.withContext
import java.io.File

/** What the runtime is doing. M1 has short jobs; the long-running session arrives in M3. */
sealed interface JobState {
    data object Idle : JobState
    data class Running(val name: String) : JobState
    data class Finished(val name: String, val ok: Boolean, val summary: String) : JobState
}

/**
 * Process-wide runtime graph: logs, paths, proot, images, probes and the current job. Lives as
 * long as the process; [SessionService] keeps the process in the foreground while a job runs.
 */
class BurrowRuntime private constructor(private val app: Context) {
    val logs = LogBuffer(mirror = { Log.i("Burrow/${it.source}", it.text) })
    val paths = RuntimePaths(File(app.applicationInfo.nativeLibraryDir), app.filesDir, app.cacheDir)
    val proot = ProotRuntime(paths, logs)
    val images = ImageInstaller(app, paths, logs)
    val probes = ProbeSuite(proot)
    val placementBench = PlacementBench(proot, paths)
    private val appVersion = app.packageManager.getPackageInfo(app.packageName, 0).longVersionCode
    val execProbe = ExecStrategyProbe(proot, paths.execStrategyCache, Build.FINGERPRINT, appVersion)

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val mainScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var current: Job? = null

    /** proot's pid while the desktop session runs, else 0. */
    @Volatile private var desktopPid = 0
    private val _desktop = MutableStateFlow(false)
    /** Whether a desktop session is running (its proot has started and not yet exited). */
    val desktop: StateFlow<Boolean> = _desktop.asStateFlow()

    /** SPEC §6.13: a hidden desktop keeps running and is frozen after [DesktopSession.FREEZE_AFTER_MS]. */
    private val freezer = SessionFreezer(
        mainScope, DesktopSession.FREEZE_AFTER_MS,
        freeze = { withContext(Dispatchers.IO) { desktopPid.takeIf { it > 0 }?.let { BurrowSession.freeze(it) } ?: -1 } },
        thaw = { withContext(Dispatchers.IO) { desktopPid.takeIf { it > 0 }?.let { BurrowSession.thaw(it) } ?: -1 } },
        log = { logs.append(LogSource.RUNTIME, it) },
    )

    /** The desktop window became visible or hidden (DisplayActivity onStart / onStop). Main thread. */
    fun desktopVisible(visible: Boolean) = freezer.visible(visible)

    private val _job = MutableStateFlow<JobState>(JobState.Idle)
    val job: StateFlow<JobState> = _job.asStateFlow()
    private val _image = MutableStateFlow<String?>(null)
    val image: StateFlow<String?> = _image.asStateFlow()
    private val _report = MutableStateFlow<CapabilityReport?>(null)
    val report: StateFlow<CapabilityReport?> = _report.asStateFlow()
    private val _download = MutableStateFlow<DownloadState>(DownloadState.Idle)
    val download: StateFlow<DownloadState> = _download.asStateFlow()
    internal fun setDownload(s: DownloadState) { _download.value = s }

    /** Image releases, or null in builds without a signing key (rootfs/minisign.pub). */
    val updater: ImageUpdater? = BuildConfig.IMAGE_PUBLIC_KEY.takeIf { it.isNotEmpty() }?.let { key ->
        ImageUpdater(
            baseUrl = BuildConfig.IMAGE_BASE_URL,
            verifier = NativeManifestVerifier(key),
            downloader = Downloader(userAgent = "Burrow/$appVersion"),
            downloadsDir = File(app.filesDir, "downloads"),
            appVersion = appVersion,
            logs = logs,
            install = { file, version, progress -> images.installVerified(file, version, progress) },
        )
    }

    private val _probeRuns = MutableStateFlow<List<ProbeRun>>(emptyList())
    val probeRuns: StateFlow<List<ProbeRun>> = _probeRuns.asStateFlow()

    private val _phantomLimit = MutableStateFlow(readPhantomLimit())
    /** Android's phantom-process limit, kept current (ADR-0013: the proot desktop needs it off). */
    val phantomLimit: StateFlow<PhantomLimit> = _phantomLimit.asStateFlow()

    init {
        // adb or Developer options change the setting while Burrow runs: follow it.
        app.contentResolver.registerContentObserver(
            android.provider.Settings.Global.getUriFor(PhantomLimit.SETTING), false,
            object : android.database.ContentObserver(android.os.Handler(android.os.Looper.getMainLooper())) {
                override fun onChange(selfChange: Boolean) = refreshPhantomLimit()
            },
        )
        logs.append(LogSource.HOST, "Burrow ${app.packageName} v$appVersion, native ${runCatching { dev.burrow.jni.BurrowNative.version() }.getOrElse { "unavailable: $it" }}")
        scope.launch { refreshImage(); refreshReport() }
    }

    fun refreshImage() {
        _image.value = runCatching { images.currentVersion() }.getOrNull()
    }

    fun refreshReport() {
        scope.launch(Dispatchers.IO) {
            val cached = _image.value?.let { execProbe.cached(it) }
            _report.value = runCatching { CapabilityProbe(app, paths).run(cached) }
                .onFailure { logs.append(LogSource.RUNTIME, "capability probe failed: $it") }
                .getOrNull()
        }
    }

    val busy get() = _job.value is JobState.Running

    fun installBundledTestImage() = launchJob("install test image") {
        val v = images.installBundledTestImage()
        refreshImage()
        true to "installed $v"
    }

    /** Debug builds only ([SideloadImage]): a dev image picked from storage. */
    val sideloadAllowed get() = BuildConfig.DEBUG

    fun installImageFile(uri: android.net.Uri) = launchJob("install image from file") {
        check(sideloadAllowed) { "installing an image from a file is only in debug builds" }
        val tmp = File(app.cacheDir, "sideload.tar.zst")
        try {
            var logged = 0L
            val r = withContext(Dispatchers.IO) {
                val input = app.contentResolver.openInputStream(uri) ?: error("cannot open $uri")
                input.use {
                    SideloadImage.extract(it, tmp) { done ->
                        if (done - logged >= 128L shl 20) { logged = done; logs.append(LogSource.RUNTIME, "copied ${done shr 20} MiB") }
                    }
                }
            }
            logs.append(LogSource.RUNTIME, "image ${r.name}: SHA-256 ${r.sha256} " +
                (r.checkedAgainst?.let { "matches its $it" } ?: "(bare tarball: compare with the CI log)"))
            images.installVerified(tmp, r.version)
        } finally {
            tmp.delete()
        }
        refreshImage()
        true to "installed ${_image.value}"
    }

    /** M1 hello: `uname -a; cat /etc/os-release` through proot, output in the Logs screen. */
    fun runHello() = launchJob("hello") {
        val strategy = selectStrategy()
        val r = probes.hello(strategy)
        r.pass to "exit ${r.exitCode} in ${r.millis} ms (strategy ${strategy.label})"
    }

    /** The M1 acceptance probes; results also go to `<external files>/m1-probes.json` for adb pull. */
    fun runProbes() = launchJob("probes") {
        val strategy = selectStrategy()
        val runs = probes.runAll(strategy)
        _probeRuns.value = runs
        val json = ProbeSuite.toJson(runs)
        app.getExternalFilesDir(null)?.let { File(it, "m1-probes.json").writeText(json) }
        for (r in runs) logs.append(LogSource.RUNTIME, "probe ${r.name} [${r.strategy.label}, ${r.identity}]: ${if (r.diagnostic) "TRACE" else if (r.pass) "PASS" else "FAIL"} (exit ${r.exitCode}, ${r.millis} ms)")
        // The selected exec strategy must pass; the other one is optional (ADR-0006).
        val (required, optional) = runs.filterNot { it.diagnostic }.partition { !(it.name == "exec-probe" && it.strategy != strategy) }
        val failed = required.filterNot { it.pass }
        val optionalFailed = optional.filterNot { it.pass }
        failed.isEmpty() to "${required.size - failed.size}/${required.size} passed" +
            (if (failed.isNotEmpty()) "; failed: ${failed.joinToString { "${it.name}[${it.strategy.label}]" }}" else "") +
            (if (optionalFailed.isNotEmpty()) "; optional failed: ${optionalFailed.joinToString { "${it.name}[${it.strategy.label}]" }}" else "")
    }

    /**
     * CPU placement bench (measurement only): native vs proot `burrow-bench`, unpinned and pinned
     * per cluster and to one core. Results go to `<external files>/m1-placement.json`.
     */
    fun runPlacementBench() = launchJob("placement bench") {
        val strategy = selectStrategy()
        val runs = placementBench.run(readCpuCapacities(), strategy)
        app.getExternalFilesDir(null)?.let { File(it, "m1-placement.json").writeText(PlacementBench.toJson(runs)) }
        for (line in PlacementBench.summary(runs)) logs.append(LogSource.RUNTIME, "placement $line")
        val failed = runs.filterNot { it.exitCode == 0 && it.ops.isNotEmpty() }
        failed.isEmpty() to "${runs.size - failed.size}/${runs.size} runs" +
            if (failed.isNotEmpty()) "; failed: ${failed.joinToString { "${it.placement} ${it.mode}" }}" else ""
    }

    /**
     * Presenter copy bench (M2, measurement only): `burrow-bench ahb` natively, in the app's own
     * process context: copy kernels, then `AHardwareBuffer` lock / copy / unlock per size, usage
     * and damage size. Each JSON line is logged; all go to `<external files>/m2-ahb.jsonl`.
     */
    fun runAhbBench() = launchJob("ahb bench") {
        val r = proot.execNative(listOf(paths.bench.path, "ahb"))
        val lines = r.output.lines().filter { it.startsWith("{") }
        app.getExternalFilesDir(null)?.let { File(it, "m2-ahb.jsonl").writeText(lines.joinToString("\n", postfix = "\n")) }
        (r.exitCode == 0 && lines.isNotEmpty()) to "${lines.size} results, exit ${r.exitCode}"
    }

    /**
     * SPIKE-8 Stage B step 2 (M5): can the guest's GPU driver render into a host graphics
     * buffer? The host half (`burrow-bench ahb-share`) allocates an `AHardwareBuffer`, writes a
     * pattern and hands its dmabuf to `burrow-gpu-probe` in the guest over a socket in
     * [RuntimePaths.run]; the probe imports it with EGL, checks the pattern and draws; the host
     * checks the drawing. Once with Zink (Turnip over KGSL), once with llvmpipe.
     */
    fun runGpuShare() = launchJob("GPU buffer test") {
        val rootfs = paths.currentRootfs() ?: error("no image installed")
        if (!File(rootfs, GPU_PROBE.removePrefix("/")).exists()) {
            logs.append(LogSource.RUNTIME, "the installed image ${_image.value} has no $GPU_PROBE: install a newer full image")
            return@launchJob false to "no GPU probe in the image"
        }
        val strategy = selectStrategy()
        paths.run.mkdirs()
        val results = mutableListOf<String>()
        var allOk = true
        for (driver in listOf("zink", "llvmpipe")) {
            val socket = File(paths.run, "burrow-ahb.sock")
            val r = coroutineScope {
                val host = async { proot.execNative(listOf(paths.bench.path, "ahb-share", "--socket", socket.path, "--size", "2800x1752", "--timeout", "60")) }
                // The host binds the socket within milliseconds; the probe retries are not needed then.
                delay(300)
                logs.append(LogSource.RUNTIME, "gpu share: guest probe with GALLIUM_DRIVER=$driver")
                proot.exec(listOf(GPU_PROBE, "/run/${socket.name}"), strategy, env = mapOf("GALLIUM_DRIVER" to driver), timeoutMillis = 90_000)
                host.await()
            }
            val line = r.output.lines().firstOrNull { it.startsWith("{") }
            if (line != null) results += line.replaceFirst("{", "{\"driver\":\"$driver\",")
            allOk = allOk && r.exitCode == 0
        }
        app.getExternalFilesDir(null)?.let { File(it, "m5-gpu-share.jsonl").writeText(results.joinToString("\n", postfix = "\n")) }
        allOk to "${results.size} results; zink and llvmpipe ${if (allOk) "both rendered into the host buffer" else "see Logs"}"
    }

    /** The host compositor's socket (M2): `/run/wayland-0` in the guest, where `/run` is [RuntimePaths.run]. */
    val waylandSocket: File get() = File(paths.run, WAYLAND_SOCKET).also { paths.run.mkdirs() }

    /**
     * M2: runs a Wayland client from the installed image (e.g. `weston-simple-shm`, `foot`)
     * against the host compositor. Runs until it exits or [stop] is called.
     */
    fun runWaylandClient(command: List<String>) = launchJob("wayland ${command.first()}") {
        val rootfs = paths.currentRootfs() ?: error("no image installed")
        val program = command.first()
        val found = if (program.startsWith("/")) File(rootfs, program).exists()
            else listOf("usr/bin", "bin", "usr/local/bin").any { File(rootfs, "$it/$program").exists() }
        if (!found) {
            logs.append(LogSource.RUNTIME, "$program is not in the installed image ${_image.value}: reinstall the test image (Home)")
            return@launchJob false to "$program not in the image; reinstall the test image"
        }
        val strategy = selectStrategy()
        val env = mapOf("WAYLAND_DISPLAY" to "/run/$WAYLAND_SOCKET", "XDG_RUNTIME_DIR" to "/run")
        val r = proot.exec(command, strategy, env = env, timeoutMillis = 24 * 3600_000L)
        r.ok to "exit ${r.exitCode} after ${r.millis} ms"
    }

    /** The running desktop session's agent link (0 when none), for a graceful stop. */
    @Volatile private var desktopAgent = 0L

    /**
     * M3: the Plasma session under proot (SPEC §6.3, §6.9, Appendix D). It needs the host
     * compositor on [RuntimePaths.desktopSocket] (DisplayActivity starts it first) and the
     * full image. Runs until the session ends; [stop] asks it to log out first.
     */
    fun runDesktop(shell: Shell, diagnose: Boolean = false, keyboard: XkbKeyboard? = null) = launchJob(if (diagnose) "KWin diagnosis" else "desktop ${shell.key}") {
        val t0 = SystemClock.elapsedRealtime()
        val rootfs = paths.currentRootfs() ?: error("no image installed")
        if (!File(rootfs, DesktopSession.SESSION_START.removePrefix("/")).exists()) {
            logs.append(LogSource.RUNTIME, "the installed image ${_image.value} has no Plasma session: install the full image (Home → Install image from file)")
            return@launchJob false to "no Plasma in the installed image"
        }
        val tierPref = app.getSharedPreferences("burrow", 0).getString(GpuTier.PREF_KEY, GpuTier.PREF_DEFAULT)
        val selection = _report.value?.selection
        val tier = GpuTier.resolve(tierPref, selection?.graphicsTier)
        val tierWhy = if (tierPref == null || tierPref == GpuTier.PREF_DEFAULT) "automatic: ${selection?.tierReason ?: "no probe yet"}" else "chosen on Home"
        refreshPhantomLimit()
        if (_phantomLimit.value == PhantomLimit.ON) {
            logs.append(LogSource.RUNTIME, "desktop: not started: Android's phantom-process limit is on and would kill Plasma's processes. Turn it off: ${PhantomLimit.ADB_COMMAND}")
            return@launchJob false to "phantom-process limit on"
        }
        val strategy = selectStrategy()
        if (diagnose) installCrashReporter(rootfs)
        paths.userRun.mkdirs()
        paths.userRun.setReadable(false, false); paths.userRun.setReadable(true, true)
        paths.userRun.setExecutable(false, false); paths.userRun.setExecutable(true, true)
        val agent = BurrowSession.agentListen(paths.controlSocket.path, appVersion.toString())
        val cpu = _report.value?.cpu
        val fakeProc = BurrowSession.fakeProcStart(
            paths.fakeProc.path, cpu?.cores ?: Runtime.getRuntime().availableProcessors(),
            System.getProperty("os.version") ?: "", SystemClock.elapsedRealtime() / 1000.0,
        )
        val dns = DnsWriter(app, File(rootfs, "etc/resolv.conf"), logs).also { it.start() }
        desktopAgent = agent
        try {
            coroutineScope {
                val watch = launch { watchAgent(agent, t0) }
                val env = DesktopSession.guestEnv(
                    shell, java.util.Locale.getDefault(), java.util.TimeZone.getDefault().id,
                    // llvmpipe threads: the big and mid cores (Appendix D).
                    cpu?.let { it.big + it.mid } ?: Runtime.getRuntime().availableProcessors(),
                    keyboard,
                    tier,
                )
                logs.append(LogSource.RUNTIME, "desktop: phantom-process limit off")
                logs.append(LogSource.RUNTIME, "desktop: graphics $tier asked ($tierWhy); the guest logs what it uses")
                logs.append(LogSource.RUNTIME, "desktop: ${shell.key} shell, LANG=${env["LANG"]}, keyboard ${keyboard?.toString() ?: "none attached (Plasma's own)"}, ${env["LP_NUM_THREADS"]} render threads; proot starting at +${SystemClock.elapsedRealtime() - t0} ms")
                val r = proot.exec(
                    if (diagnose) listOf("/bin/sh", "-c", DesktopSession.KWIN_DIAGNOSIS) else listOf(DesktopSession.SESSION_START, shell.key),
                    strategy, sigsysLog = BuildConfig.DEBUG,
                    identity = Identity.User(DesktopSession.UID, DesktopSession.UID), env = env,
                    timeoutMillis = 30L * 24 * 3600_000, fakeProc = paths.fakeProc,
                    onStarted = { pid ->
                        desktopPid = pid
                        _desktop.value = true
                        mainScope.launch { freezer.sessionRunning(true) }
                    },
                )
                watch.cancel()
                val state = AgentState.parse(BurrowSession.agentState(agent))
                (r.exitCode == 0) to "session ended: exit ${r.exitCode}" + (state?.exited?.let { ", SessionExited $it" } ?: "")
            }
        } finally {
            desktopAgent = 0L
            desktopPid = 0
            _desktop.value = false
            mainScope.launch { freezer.sessionRunning(false) }
            dns.stop()
            BurrowSession.close(fakeProc)
            BurrowSession.close(agent)
        }
    }

    /** Debug builds: copies the crash reporter into the rootfs (read-only, as strategy A needs). */
    private fun installCrashReporter(rootfs: File) {
        val target = File(rootfs, DesktopSession.SEGV_GUEST)
        runCatching {
            target.parentFile?.mkdirs()
            target.delete()
            app.assets.open(DesktopSession.SEGV_ASSET).use { input -> target.outputStream().use { input.copyTo(it) } }
            target.setReadOnly()
        }.onFailure { logs.append(LogSource.RUNTIME, "diag: no crash reporter in this build: $it") }
    }

    private fun readPhantomLimit(): PhantomLimit =
        PhantomLimit.of(android.provider.Settings.Global.getString(app.contentResolver, PhantomLimit.SETTING))

    fun refreshPhantomLimit() {
        _phantomLimit.value = readPhantomLimit()
    }

    /** [stop], then [after] once the job has ended (at most ~12 s later). */
    fun stopThen(after: () -> Unit) {
        stop()
        scope.launch {
            withTimeoutOrNull(12_000) { _job.first { it !is JobState.Running } }
            after()
        }
    }

    /** Logs the cold-start phases as the agent reports them (SPEC §7: tap Start → panel). */
    private suspend fun watchAgent(agent: Long, t0: Long) {
        var connected = false
        while (true) {
            val s = AgentState.parse(BurrowSession.agentState(agent)) ?: return
            val now = SystemClock.elapsedRealtime() - t0
            if (s.connected && !connected) {
                connected = true
                logs.append(LogSource.RUNTIME, "desktop: agent ${s.agentVersion} connected at +$now ms")
            }
            if (s.refused) {
                logs.append(LogSource.RUNTIME, "desktop: the image's agent speaks another protocol: update the image")
                return
            }
            s.readyMs?.let {
                logs.append(LogSource.RUNTIME, "desktop: SessionReady (plasmashell on the bus) at +$now ms; agent start → ready $it ms")
                // Android may kill "phantom" processes beyond 32 across apps (SPEC §6.3).
                desktopPid.takeIf { p -> p > 0 }?.let { p ->
                    logs.append(LogSource.RUNTIME, "desktop: ${BurrowSession.guestProcessCount(p)} guest processes at SessionReady")
                }
                return
            }
            delay(if (now < 60_000) 100 else 1000)
        }
    }

    /**
     * Stops the current job. A desktop session is asked to log out first (SPEC §6.13: up to
     * 10 s), then proot is killed with everything in it.
     */
    fun stop() {
        // A frozen session must run again to log out (SPEC §6.13).
        mainScope.launch { freezer.beforeStop() }
        val agent = desktopAgent
        if (agent != 0L && BurrowSession.agentRequestStop(agent)) {
            logs.append(LogSource.RUNTIME, "desktop: logging out")
            scope.launch {
                if (withTimeoutOrNull(10_000) { _job.first { it !is JobState.Running } } == null) {
                    logs.append(LogSource.RUNTIME, "desktop: no logout within 10 s, killing the session")
                    current?.cancel()
                }
            }
        } else {
            current?.cancel()
        }
    }

    private suspend fun selectStrategy(): ExecStrategy {
        val image = _image.value ?: error("no image installed")
        val r = execProbe.strategy(image)
        logs.append(LogSource.RUNTIME, "exec strategy ${r.strategy.label} (A ${if (r.directOk) "works" else "fails"})")
        refreshReport()
        return r.strategy
    }

    private fun launchJob(name: String, block: suspend () -> Pair<Boolean, String>): Boolean {
        if (busy) return false
        _job.value = JobState.Running(name)
        current = scope.launch {
            val state = try {
                val (ok, summary) = block()
                JobState.Finished(name, ok, summary)
            } catch (e: CancellationException) {
                JobState.Finished(name, false, "stopped")
            } catch (e: Throwable) {
                logs.append(LogSource.RUNTIME, "$name failed: $e")
                JobState.Finished(name, false, e.message ?: e.toString())
            }
            logs.append(LogSource.RUNTIME, "$name: ${state.summary}")
            _job.value = state
        }
        return true
    }

    companion object {
        const val WAYLAND_SOCKET = "wayland-0"
        /** SPIKE-8 Stage B step 2, guest half (burrow-guest .deb). */
        const val GPU_PROBE = "/usr/lib/burrow/burrow-gpu-probe"
        @Volatile private var instance: BurrowRuntime? = null
        fun get(context: Context): BurrowRuntime =
            instance ?: synchronized(this) { instance ?: BurrowRuntime(context.applicationContext).also { instance = it } }
    }
}

val ExecStrategy.label get() = if (this == ExecStrategy.DIRECT) "A" else "B"
