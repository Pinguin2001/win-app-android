package dev.burrow.runtime

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** A CPU placement for proot and its guest (null cpus = unpinned). */
data class Placement(val name: String, val cpus: Set<Int>?)

@Serializable
data class BenchOp(val op: String, val n: Int, val p50Us: Double, val p99Us: Double)

/** One `burrow-bench` run: [mode] is `native` (Android build, no proot) or `proot` (guest build). */
@Serializable
data class PlacementRun(
    val placement: String,
    val cpus: List<Int>?,
    val mode: String,
    val exitCode: Int,
    val millis: Long,
    val cpusAllowed: String?,
    val ops: List<BenchOp>,
    val output: String,
)

/**
 * Measurement only (SPEC §7, M7 co-location input): `burrow-bench` natively and under proot,
 * unpinned and pinned with `taskset` to each CPU cluster and to one core. Shows how much of
 * proot's per-syscall cost comes from tracer and tracee waking each other across cores.
 */
class PlacementBench(private val runtime: ProotRuntime, private val paths: RuntimePaths) {

    suspend fun run(capacities: List<Int>, strategy: ExecStrategy, iterations: Int = 5000): List<PlacementRun> {
        val rootfs = paths.currentRootfs() ?: error("no image installed")
        val n = iterations.toString()
        return buildList {
            for (p in placements(capacities, allowedCpus())) {
                // Same files for both: the native run reads them through the rootfs directory.
                val native = runtime.execNative(
                    listOf(paths.bench.path, "--iterations", n, "--path", "$rootfs/usr/lib/os-release",
                        "--link", "$rootfs/etc/os-release", "--exec", "/system/bin/true"),
                    p.cpus,
                )
                add(toRun(p, "native", native))
                val guest = runtime.exec(listOf("${ProbeSuite.TESTS}/burrow-bench", "--iterations", n), strategy, cpus = p.cpus)
                add(toRun(p, "proot", guest))
            }
        }
    }

    private fun toRun(p: Placement, mode: String, r: ExecResult): PlacementRun {
        val (allowed, ops) = parse(r.output)
        return PlacementRun(p.name, p.cpus?.sorted(), mode, r.exitCode, r.millis, allowed, ops, r.output.takeLast(4000))
    }

    companion object {
        /**
         * Unpinned; each cluster (CPUs of equal `cpu_capacity`); and one core of the fastest
         * cluster that has several, where tracer and tracee must share it.
         */
        fun placements(capacities: List<Int>, allowed: Set<Int>? = null): List<Placement> {
            // Android confines each app to a cpuset (the prime core is often outside it);
            // pinning to a CPU outside it fails with EINVAL, so only allowed CPUs are used.
            val clusters = capacities.withIndex()
                .filter { allowed == null || it.index in allowed }
                .groupBy({ it.value }, { it.index }).toSortedMap()
            val names = when (clusters.size) {
                1 -> listOf("all")
                2 -> listOf("little", "big")
                3 -> listOf("little", "mid", "big")
                else -> clusters.keys.mapIndexed { i, _ -> "cluster$i" }
            }
            return buildList {
                add(Placement("unpinned", null))
                clusters.values.forEachIndexed { i, cpus -> add(Placement("${names[i]} (cpus ${cpus.joinToString(",")})", cpus.toSet())) }
                clusters.entries.lastOrNull { it.value.size > 1 }?.let { (_, cpus) ->
                    add(Placement("one core (cpu ${cpus.first()})", setOf(cpus.first())))
                }
            }
        }

        /** Parses a kernel CPU list such as `0-2,4,6-7`; null if malformed. */
        fun parseCpuList(list: String): Set<Int>? = runCatching {
            list.trim().split(',').filter { it.isNotBlank() }.flatMap { part ->
                val (a, b) = part.split('-').map { it.trim().toInt() }.let { it.first() to it.last() }
                (a..b).toList()
            }.toSet().takeIf { it.isNotEmpty() }
        }.getOrNull()

        /** The CPUs this process may use (`Cpus_allowed_list`), or null if unknown. */
        fun allowedCpus(): Set<Int>? = runCatching {
            java.io.File("/proc/self/status").readLines()
                .firstOrNull { it.startsWith("Cpus_allowed_list:") }
                ?.substringAfter(':')?.let(::parseCpuList)
        }.getOrNull()

        /** The `affinity` line and the op lines of `burrow-bench` output; other lines are ignored. */
        fun parse(output: String): Pair<String?, List<BenchOp>> {
            var allowed: String? = null
            val ops = mutableListOf<BenchOp>()
            for (line in output.lineSequence().map { it.trim() }.filter { it.startsWith("{") }) {
                val o = runCatching { Json.parseToJsonElement(line).jsonObject }.getOrNull() ?: continue
                val op = o["op"]?.jsonPrimitive?.content ?: continue
                if (op == "affinity") {
                    allowed = o["cpus_allowed"]?.jsonPrimitive?.content
                    continue
                }
                val n = o["n"]?.jsonPrimitive?.intOrNull ?: continue
                val p50 = o["p50_us"]?.jsonPrimitive?.doubleOrNull ?: continue
                val p99 = o["p99_us"]?.jsonPrimitive?.doubleOrNull ?: continue
                ops += BenchOp(op, n, p50, p99)
            }
            return allowed to ops
        }

        /** One line per placement: p50 native → proot for each op. */
        fun summary(runs: List<PlacementRun>): List<String> =
            runs.groupBy { it.placement }.map { (placement, rs) ->
                val native = rs.firstOrNull { it.mode == "native" }?.ops.orEmpty().associateBy { it.op }
                val proot = rs.firstOrNull { it.mode == "proot" }?.ops.orEmpty().associateBy { it.op }
                val parts = (proot.keys + native.keys).distinct().map { op ->
                    "$op ${native[op]?.p50Us ?: "?"} → ${proot[op]?.p50Us ?: "?"} µs"
                }
                "$placement: ${parts.joinToString("; ").ifEmpty { "no results" }}"
            }

        private val JSON = Json { prettyPrint = true; encodeDefaults = true }
        fun toJson(runs: List<PlacementRun>): String =
            JSON.encodeToString(kotlinx.serialization.builtins.ListSerializer(PlacementRun.serializer()), runs)
    }
}
