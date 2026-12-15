package dev.burrow.desktop

import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import dev.burrow.runtime.BurrowRuntime
import dev.burrow.runtime.ExecStrategy
import dev.burrow.runtime.ProbeSuite
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/**
 * M1 acceptance on a device (SPEC §11 M1, §10.3): install the bundled test rootfs, pick the
 * exec strategy, then run `uname`, `exec-probe` with both strategies and `sigsys-probe` (as
 * root and as the session user) through proot. No process may die of SIGSYS.
 *
 * Results: logcat tag `BurrowM1`, and `Android/data/dev.burrow.desktop/files/m1-instrumented.json`.
 */
@RunWith(AndroidJUnit4::class)
class ProotOnDeviceTest {
    @Test
    fun m1Acceptance() = runBlocking {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val runtime = BurrowRuntime.get(context)
        assertTrue("debug build must bundle the test rootfs", runtime.images.hasBundledTestImage())

        val version = runtime.images.installBundledTestImage()
        runtime.refreshImage()
        runtime.paths.execStrategyCache.delete()
        val strategy = runtime.execProbe.strategy(version)
        Log.i(TAG, "exec strategy: $strategy")

        val runs = runtime.probes.runAll(strategy.strategy)
        val json = ProbeSuite.toJson(runs)
        context.getExternalFilesDir(null)?.let { File(it, "m1-instrumented.json").writeText(json) }
        for (r in runs) Log.i(TAG, "${if (r.pass) "PASS" else "FAIL"} ${r.name} [${r.strategy}, ${r.identity}] exit ${r.exitCode} ${r.millis} ms\n${r.output.takeLast(3000)}")

        val byName = runs.groupBy { it.name }
        assertTrue("uname through proot", byName.getValue("hello").all { it.pass })
        // The selected strategy must work; B is the guaranteed fallback, so it must always work too.
        assertTrue("exec-probe with the selected strategy", byName.getValue("exec-probe").first { it.strategy == strategy.strategy }.pass)
        assertTrue("exec-probe with Strategy B", byName.getValue("exec-probe").first { it.strategy == ExecStrategy.MEMFD }.pass)
        assertTrue("sigsys-probe as root and as user", byName.getValue("sigsys-probe").all { it.pass })
        assertTrue("no process died of SIGSYS", runs.none { ProbeSuite.SIGSYS_DEATH in it.output })
    }

    companion object {
        private const val TAG = "BurrowM1"
    }
}
