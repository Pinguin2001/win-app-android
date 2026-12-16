package dev.burrow.runtime

import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** Process handling of [ProotRuntime] with `/bin/sh` standing in for proot. */
class ProotRuntimeTest {
    @get:Rule val tmp = TemporaryFolder()

    private fun runtime(logs: LogBuffer, argv: (ProotSpec) -> List<String>): ProotRuntime {
        val paths = RuntimePaths(tmp.newFolder("lib"), tmp.newFolder("files"), tmp.newFolder("cache"))
        return ProotRuntime(paths, logs) { spec -> HostCommand(argv(spec), mapOf("FROM_HOST" to "yes")) }
    }

    @Test
    fun streamsMergedOutputAndExitCode() = runBlocking {
        val logs = LogBuffer()
        val rt = runtime(logs) { listOf("/bin/sh", "-c", "echo out; echo err >&2; echo env=\$FROM_HOST; exit 3") }
        val r = rt.exec(listOf("ignored"), ExecStrategy.DIRECT, rootfs = tmp.root)
        assertEquals(3, r.exitCode)
        assertEquals(listOf("out", "err", "env=yes"), r.output.lines().filter { it.isNotEmpty() })
        val guest = logs.lines.value.filter { it.source == LogSource.GUEST }.map { it.text }
        assertEquals(listOf("out", "err", "env=yes"), guest)
    }

    @Test
    fun hostEnvironmentIsReplacedNotInherited() = runBlocking {
        val rt = runtime(LogBuffer()) { listOf("/bin/sh", "-c", "echo home=\${HOME:-unset}") }
        assertEquals("home=unset", rt.exec(listOf("x"), ExecStrategy.DIRECT, rootfs = tmp.root).output.trim())
    }

    @Test
    fun timesOut() = runBlocking {
        val rt = runtime(LogBuffer()) { listOf("/bin/sh", "-c", "sleep 30") }
        val r = rt.exec(listOf("x"), ExecStrategy.DIRECT, timeoutMillis = 300, rootfs = tmp.root)
        assertTrue(r.timedOut)
        assertTrue(r.millis < 10_000)
    }

    @Test
    fun cancellationKillsTheProcess() = runBlocking {
        val marker = tmp.newFile("pid")
        val rt = runtime(LogBuffer()) { listOf("/bin/sh", "-c", "echo \$\$ > ${marker.path}; exec sleep 30") }
        val job = async { rt.exec(listOf("x"), ExecStrategy.DIRECT, rootfs = tmp.root) }
        while (marker.readText().isBlank()) delay(20)
        val t0 = System.nanoTime()
        job.cancel()
        runCatching { job.await() }
        assertTrue((System.nanoTime() - t0) / 1_000_000 < 5000)
        val pid = marker.readText().trim()
        assertTrue("process $pid still alive", !java.io.File("/proc/$pid").exists())
    }

    /**
     * Killing proot closes its output pipe under the reader thread. That must end the reader
     * quietly: an uncaught exception there crashed the app on back from the display (Tab S9 run 4).
     */
    @Test
    fun cancellationWhileOutputIsStreamingThrowsNothingOnTheReader() = runBlocking {
        val uncaught = java.util.Collections.synchronizedList(mutableListOf<Throwable>())
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { _, e -> uncaught.add(e) }
        try {
            val logs = LogBuffer()
            val rt = runtime(logs) { listOf("/bin/sh", "-c", "while :; do echo line; done") }
            repeat(20) {
                logs.clear()
                val job = async(kotlinx.coroutines.Dispatchers.IO) { rt.exec(listOf("x"), ExecStrategy.DIRECT, rootfs = tmp.root) }
                while (logs.lines.value.none { it.source == LogSource.GUEST }) delay(5)
                job.cancel()
                runCatching { job.await() }
            }
            Thread.sleep(300)
            assertEquals(emptyList<Throwable>(), uncaught.toList())
        } finally {
            Thread.setDefaultUncaughtExceptionHandler(previous)
        }
    }

    @Test
    fun specCarriesStrategyAndIdentity() = runBlocking {
        var seen: ProotSpec? = null
        val rt = runtime(LogBuffer()) { seen = it; listOf("/bin/true") }
        rt.exec(listOf("/bin/x"), ExecStrategy.MEMFD, Identity.User(), sigsysLog = true, rootfs = tmp.root)
        val s = seen!!
        assertEquals(ExecStrategy.MEMFD, s.execStrategy)
        assertEquals(Identity.User(1000, 1000), s.identity)
        assertTrue(s.sigsysLog)
        assertTrue(s.home!!.endsWith("/files/home"))
    }
}
