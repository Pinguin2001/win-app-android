package dev.burrow.runtime

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** One probe run inside the guest. */
@Serializable
data class ProbeRun(
    val name: String,
    val strategy: ExecStrategy,
    val identity: String,
    val exitCode: Int,
    val millis: Long,
    val pass: Boolean,
    val output: String,
    /** Evidence collected after a failure; not part of the pass count. */
    val diagnostic: Boolean = false,
)

/**
 * The M1 acceptance runs (SPEC §11 M1, §10.3): `uname`, `exec-probe` with both strategies,
 * `sigsys-probe` as root and as the session user, and a short `burrow-bench`. Needs an image
 * that contains `/opt/burrow-tests` (the test image). Used by the app's *Run probes* action
 * and by the instrumented test.
 */
class ProbeSuite(private val runtime: ProotRuntime) {

    suspend fun hello(strategy: ExecStrategy): ProbeRun =
        run("hello", HELLO, strategy) { it.ok && it.output.contains("Linux") }

    suspend fun runAll(selected: ExecStrategy): List<ProbeRun> = buildList {
        add(hello(selected))
        for (s in ExecStrategy.entries) {
            val r = run("exec-probe", listOf("$TESTS/exec-probe"), s) { it.ok }
            add(r)
            // A failing strategy usually dies in proot's loader (exit 182) without a word:
            // rerun it with proot's trace so the report shows the syscall that failed.
            if (!r.pass) add(run("exec-probe-trace", listOf("$TESTS/exec-probe"), s, hostEnv = TRACE, diagnostic = true) { true })
        }
        // 0 = every blocked syscall handled and the signal checks passed (SPIKE-2).
        add(run("sigsys-probe", listOf("$TESTS/sigsys-probe"), selected, sigsysLog = true) { it.ok && SIGSYS_DEATH !in it.output })
        add(run("sigsys-probe", listOf("$TESTS/sigsys-probe"), selected, Identity.User(), sigsysLog = true) { it.ok && SIGSYS_DEATH !in it.output })
        add(run("burrow-bench", listOf("$TESTS/burrow-bench", "--iterations", "5000"), selected) { it.ok })
    }

    private suspend fun run(
        name: String,
        command: List<String>,
        strategy: ExecStrategy,
        identity: Identity = Identity.FakeRoot,
        sigsysLog: Boolean = false,
        hostEnv: Map<String, String> = emptyMap(),
        diagnostic: Boolean = false,
        pass: (ExecResult) -> Boolean,
    ): ProbeRun {
        val r = runtime.exec(command, strategy, identity, sigsysLog = sigsysLog, hostEnv = hostEnv)
        return ProbeRun(
            name = name,
            strategy = strategy,
            identity = if (identity is Identity.User) "user" else "root",
            exitCode = r.exitCode,
            millis = r.millis,
            pass = pass(r),
            output = r.output.takeLast(20_000),
            diagnostic = diagnostic,
        )
    }

    companion object {
        const val TESTS = "/opt/burrow-tests"
        const val SIGSYS_DEATH = "KILLED BY SIGSYS"
        /** proot's syscall trace (enter/exit with results), enough to see a loader failure. */
        val TRACE = mapOf("PROOT_VERBOSE" to "4")
        val HELLO = listOf("/bin/bash", "-lc", "uname -a; cat /etc/os-release")

        private val JSON = Json { prettyPrint = true; encodeDefaults = true }
        fun toJson(runs: List<ProbeRun>): String = JSON.encodeToString(kotlinx.serialization.builtins.ListSerializer(ProbeRun.serializer()), runs)
    }
}
