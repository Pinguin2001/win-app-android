package dev.burrow.runtime

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.runInterruptible
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import java.io.File
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlin.coroutines.coroutineContext

/**
 * App-private locations the proot backend uses (SPEC §6.3, §6.5). Derived from three
 * Android directories so it can be built in tests without a Context.
 */
data class RuntimePaths(val nativeLibDir: File, val filesDir: File, val cacheDir: File) {
    /** proot and its loader ship as lib*.so so they are extracted where execve() is allowed. */
    val proot get() = File(nativeLibDir, "libproot.so")
    val loader get() = File(nativeLibDir, "libproot-loader.so")
    val prootTmp get() = File(cacheDir, "proot-tmp")
    val imagesDir get() = File(filesDir, "images")
    /** `/home/user`, outside the rootfs so a base reinstall keeps it. */
    val home get() = File(filesDir, "home")
    val run get() = File(filesDir, "run")
    val tmp get() = File(filesDir, "tmp")
    val execStrategyCache get() = File(filesDir, "exec-strategy.json")
    /** The desktop session's `XDG_RUNTIME_DIR` (`/run/user/1000` in the guest). */
    val userRun get() = File(run, "user/${DesktopSession.UID}")
    /** The host compositor's socket for the desktop session (`$XDG_RUNTIME_DIR/burrow-0`). */
    val desktopSocket get() = File(userRun, DesktopSession.SOCKET_NAME)
    /** The agent's control socket (`$XDG_RUNTIME_DIR/burrow/control.sock`, SPEC §6.9). */
    val controlSocket get() = File(userRun, "burrow/control.sock")
    /** Fake `/proc` files the host keeps current (SPEC §6.3). */
    val fakeProc get() = File(filesDir, "fake-proc")
    /** `burrow-bench` built for Android itself: the native baseline of the placement bench. */
    val bench get() = File(nativeLibDir, "libburrow_bench.so")

    /** The installed rootfs `images/current` points at, resolved, or null if none. */
    fun currentRootfs(): File? =
        File(imagesDir, "current/rootfs").takeIf { it.isDirectory }?.canonicalFile
}

data class ExecResult(val exitCode: Int, val output: String, val millis: Long, val timedOut: Boolean) {
    val ok get() = exitCode == 0 && !timedOut
}

/**
 * Runs guest commands through proot (SPEC §6.3). M1 scope: one command at a time with its
 * output streamed to [logs]; the long-running Plasma session (`LinuxRuntime`/`RunningSession`,
 * §6.2) builds on this in M3.
 */
class ProotRuntime(
    private val paths: RuntimePaths,
    private val logs: LogBuffer,
    private val commands: CommandBuilder = NativeCommandBuilder,
) {
    /**
     * Runs [command] in the installed rootfs and returns its exit code and output (stdout and
     * stderr merged). Cancelling the coroutine kills proot, which kills every guest process
     * (`--kill-on-exit`). [hostEnv] adds variables for proot itself (e.g. `PROOT_VERBOSE`).
     * [onStarted] gets proot's pid once it runs (the desktop session freezes it, SPEC §6.13).
     */
    suspend fun exec(
        command: List<String>,
        strategy: ExecStrategy,
        identity: Identity = Identity.FakeRoot,
        env: Map<String, String> = emptyMap(),
        sigsysLog: Boolean = false,
        hostEnv: Map<String, String> = emptyMap(),
        cpus: Set<Int>? = null,
        timeoutMillis: Long = 10 * 60_000L,
        rootfs: File = paths.currentRootfs() ?: error("no image installed"),
        fakeProc: File? = null,
        onStarted: (Int) -> Unit = {},
    ): ExecResult {
        for (d in listOf(paths.prootTmp, paths.home, paths.run, File(paths.run, "shm"), paths.tmp)) d.mkdirs()
        val spec = ProotSpec(
            proot = paths.proot.path,
            loader = paths.loader.path,
            prootTmp = paths.prootTmp.path,
            rootfs = rootfs.path,
            home = paths.home.path,
            runDir = paths.run.path,
            tmpDir = paths.tmp.path,
            fakeProc = fakeProc?.path,
            identity = identity,
            execStrategy = strategy,
            sigsysLog = sigsysLog,
            env = env,
            command = command,
        )
        val host = commands.build(spec).let { if (hostEnv.isEmpty()) it else it.copy(env = it.env + hostEnv) }.pinnedTo(cpus)
        logs.append(LogSource.RUNTIME, "exec [${strategy.name.lowercase()}, ${identityLabel(identity)}${cpusLabel(cpus)}]: ${command.joinToString(" ")}")
        return runHost(host, timeoutMillis, onStarted)
    }

    /** Runs an Android executable from nativeLibraryDir directly (no proot), e.g. a native baseline. */
    suspend fun execNative(argv: List<String>, cpus: Set<Int>? = null, timeoutMillis: Long = 5 * 60_000L): ExecResult {
        logs.append(LogSource.RUNTIME, "exec [native${cpusLabel(cpus)}]: ${argv.joinToString(" ")}")
        return runHost(HostCommand(argv, emptyMap()).pinnedTo(cpus), timeoutMillis)
    }

    private fun cpusLabel(cpus: Set<Int>?) = cpus?.let { ", cpus ${it.sorted().joinToString(",")}" } ?: ""

    /** Starts [host] with exactly its environment, streams its output, enforces [timeoutMillis]. */
    internal suspend fun runHost(host: HostCommand, timeoutMillis: Long, onStarted: (Int) -> Unit = {}): ExecResult = withContext(Dispatchers.IO) {
        val t0 = System.nanoTime()
        val pb = ProcessBuilder(host.argv).redirectErrorStream(true)
        pb.environment().clear()
        pb.environment().putAll(host.env)
        val children = ChildProcesses()
        val before = children.snapshot()
        val process = pb.start()
        children.started(before, host.argv)?.let(onStarted)
        val out = StringBuilder()
        val reader = Thread({
            try {
                process.inputStream.bufferedReader().useLines { lines ->
                    for (line in lines) {
                        synchronized(out) { out.appendLine(line) }
                        logs.append(LogSource.GUEST, line)
                    }
                }
            } catch (_: IOException) {
                // Killing proot closes the pipe under us ("Stream closed", or on Android
                // "read interrupted by close()"): the output simply ends there.
            }
        }, "proot-output").apply { isDaemon = true; start() }

        var timedOut = false
        try {
            val finished = withTimeoutOrNull(timeoutMillis) {
                runInterruptible { process.waitFor() }
                true
            }
            if (finished == null) {
                timedOut = true
                process.destroyForcibly()
            }
        } finally {
            if (process.isAlive) {
                // Cancelled: SIGKILL proot; --kill-on-exit takes the guest processes with it.
                process.destroyForcibly()
                withContext(NonCancellable) { runInterruptible { process.waitFor(5, TimeUnit.SECONDS) } }
            }
            withContext(NonCancellable) { runInterruptible { reader.join(2000) } }
        }
        coroutineContext.ensureActive()
        val code = if (timedOut) -1 else process.exitValue()
        val ms = (System.nanoTime() - t0) / 1_000_000
        logs.append(LogSource.RUNTIME, "exit $code after $ms ms${if (timedOut) " (timed out)" else ""}")
        ExecResult(code, synchronized(out) { out.toString() }, ms, timedOut)
    }

    private fun identityLabel(i: Identity) = when (i) {
        Identity.FakeRoot -> "root"
        is Identity.User -> "uid ${i.uid}"
    }
}
