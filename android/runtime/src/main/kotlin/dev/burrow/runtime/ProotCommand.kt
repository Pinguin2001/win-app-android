package dev.burrow.runtime

import dev.burrow.jni.BurrowNative
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** Exec strategy (SPEC §6.3, SPIKE-1). Serialized names match the Rust enum. */
@Serializable
enum class ExecStrategy {
    /** A: ELF files mapped straight from the read-only rootfs. */
    @SerialName("Direct") DIRECT,
    /** B: ELF files served from sealed memfd copies. */
    @SerialName("Memfd") MEMFD,
}

/** Who a guest command runs as. JSON shape matches Rust's `Identity` (`"FakeRoot"` or `{"User":{...}}`). */
sealed interface Identity {
    data object FakeRoot : Identity
    data class User(val uid: Int = 1000, val gid: Int = 1000) : Identity
}

/** Mirror of Rust's `burrow_runtime::proot::ProotSpec` (camelCase JSON). */
data class ProotSpec(
    val proot: String,
    val loader: String,
    val prootTmp: String,
    val rootfs: String,
    val home: String? = null,
    val runDir: String? = null,
    val tmpDir: String? = null,
    val fakeProc: String? = null,
    val androidStorage: String? = null,
    val identity: Identity = Identity.FakeRoot,
    val execStrategy: ExecStrategy = ExecStrategy.DIRECT,
    val sigsysLog: Boolean = false,
    val workdir: String = "",
    val env: Map<String, String> = emptyMap(),
    val command: List<String>,
) {
    fun toJson(): String {
        val o = buildMap<String, Any?> {
            put("proot", proot); put("loader", loader); put("prootTmp", prootTmp); put("rootfs", rootfs)
            put("home", home); put("runDir", runDir); put("tmpDir", tmpDir); put("fakeProc", fakeProc)
            put("androidStorage", androidStorage)
            put("identity", when (identity) {
                Identity.FakeRoot -> "FakeRoot"
                is Identity.User -> mapOf("User" to mapOf("uid" to identity.uid, "gid" to identity.gid))
            })
            put("execStrategy", if (execStrategy == ExecStrategy.DIRECT) "Direct" else "Memfd")
            put("sigsysLog", sigsysLog); put("workdir", workdir); put("env", env); put("command", command)
        }
        return Json.encodeToString(JsonValues.toElement(o))
    }
}

/** The host process to start (Rust's `HostCommand`). */
@Serializable
data class HostCommand(val argv: List<String>, val env: Map<String, String>)

/** Android's toybox `taskset`; the affinity it sets is inherited by proot and every guest process. */
const val TASKSET = "/system/bin/taskset"

/** Hex CPU mask for `taskset` (bit n = CPU n). */
fun cpuMask(cpus: Set<Int>): String {
    require(cpus.isNotEmpty() && cpus.all { it >= 0 }) { "bad CPU set $cpus" }
    return cpus.fold(java.math.BigInteger.ZERO) { m, c -> m.setBit(c) }.toString(16)
}

/** This command restricted to [cpus]; null leaves it unpinned. */
fun HostCommand.pinnedTo(cpus: Set<Int>?): HostCommand =
    if (cpus == null) this else copy(argv = listOf(TASKSET, cpuMask(cpus)) + argv)

/** Turns a [ProotSpec] into a [HostCommand]. The app uses [NativeCommandBuilder]; tests use fakes. */
fun interface CommandBuilder {
    fun build(spec: ProotSpec): HostCommand
}

object NativeCommandBuilder : CommandBuilder {
    private val json = Json { ignoreUnknownKeys = true }
    override fun build(spec: ProotSpec): HostCommand =
        json.decodeFromString(HostCommand.serializer(), BurrowNative.prootCommand(spec.toJson()))
}
