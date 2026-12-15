package dev.burrow.runtime

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import java.io.File

/** Cached outcome of the exec-strategy probe, valid for one OS build + app version + image. */
@Serializable
data class ExecStrategyResult(
    val strategy: ExecStrategy,
    val directOk: Boolean,
    val memfdOk: Boolean?,
    val fingerprint: String,
    val appVersion: Long,
    val image: String,
    val detail: String = "",
)

/**
 * Picks the exec strategy (SPEC §6.3, SPIKE-1): A (direct) whenever it works, else B (memfd),
 * which must work. Probed once per device OS build, app version and image, then cached.
 */
class ExecStrategyProbe(
    private val runtime: ProotRuntime,
    private val cacheFile: File,
    private val fingerprint: String,
    private val appVersion: Long,
) {
    private val json = Json { ignoreUnknownKeys = true }

    /** A command that needs the loader, ld.so, a shared library and a fork+exec to succeed. */
    private val check = listOf("/bin/sh", "-c", "/bin/true && echo $MARKER")

    fun cached(image: String): ExecStrategyResult? = runCatching {
        json.decodeFromString(ExecStrategyResult.serializer(), cacheFile.readText())
    }.getOrNull()?.takeIf { it.fingerprint == fingerprint && it.appVersion == appVersion && it.image == image }

    suspend fun strategy(image: String): ExecStrategyResult {
        cached(image)?.let { return it }
        val direct = runtime.exec(check, ExecStrategy.DIRECT, timeoutMillis = 60_000)
        val directOk = passed(direct)
        val memfd = if (directOk) null else runtime.exec(check, ExecStrategy.MEMFD, timeoutMillis = 60_000)
        val result = decide(directOk, memfd?.let(::passed), fingerprint, appVersion, image,
            detail = if (directOk) "" else direct.output.takeLast(2000))
        cacheFile.writeText(json.encodeToString(ExecStrategyResult.serializer(), result))
        return result
    }

    companion object {
        const val MARKER = "burrow-exec-ok"

        fun passed(r: ExecResult) = r.ok && r.output.contains(MARKER)

        /** Pure decision rule. B is the guaranteed fallback, so it is chosen even if its run failed. */
        fun decide(directOk: Boolean, memfdOk: Boolean?, fingerprint: String, appVersion: Long, image: String, detail: String = "") =
            ExecStrategyResult(
                strategy = if (directOk) ExecStrategy.DIRECT else ExecStrategy.MEMFD,
                directOk = directOk,
                memfdOk = memfdOk,
                fingerprint = fingerprint,
                appVersion = appVersion,
                image = image,
                detail = detail,
            )
    }
}
