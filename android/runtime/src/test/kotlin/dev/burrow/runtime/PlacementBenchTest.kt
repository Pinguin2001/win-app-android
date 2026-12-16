package dev.burrow.runtime

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PlacementBenchTest {

    @Test
    fun tabS9LikeTopologyGivesClustersAndOneCore() {
        // Snapdragon 8 Gen 2 style: 3 little, 2+2 mid (two capacities), 1 prime.
        val caps = listOf(411, 411, 411, 869, 869, 857, 857, 1024)
        val p = PlacementBench.placements(caps)
        assertEquals(
            listOf("unpinned", "cluster0 (cpus 0,1,2)", "cluster1 (cpus 5,6)", "cluster2 (cpus 3,4)", "cluster3 (cpus 7)", "one core (cpu 3)"),
            p.map { it.name },
        )
        assertNull(p[0].cpus)
        assertEquals(setOf(7), p[4].cpus)
        assertEquals(setOf(3), p.last().cpus)
    }

    @Test
    fun cpusOutsideTheAppCpusetAreLeftOut() {
        // Tab S9 run 3: cpu 7 (prime) was not allowed, taskset failed with EINVAL.
        val caps = listOf(411, 411, 411, 869, 869, 857, 857, 1024)
        val p = PlacementBench.placements(caps, allowed = setOf(0, 1, 2, 3, 4, 5, 6))
        assertEquals(
            listOf("unpinned", "little (cpus 0,1,2)", "mid (cpus 5,6)", "big (cpus 3,4)", "one core (cpu 3)"),
            p.map { it.name },
        )
    }

    @Test
    fun cpuLists() {
        assertEquals(setOf(0, 1, 2, 4, 6, 7), PlacementBench.parseCpuList("0-2,4,6-7"))
        assertEquals(setOf(3), PlacementBench.parseCpuList("3\n"))
        assertNull(PlacementBench.parseCpuList("x"))
        assertNull(PlacementBench.parseCpuList(""))
    }

    @Test
    fun threeClustersAreNamed() {
        val p = PlacementBench.placements(listOf(400, 400, 800, 800, 1024))
        assertEquals(listOf("unpinned", "little (cpus 0,1)", "mid (cpus 2,3)", "big (cpus 4)", "one core (cpu 2)"), p.map { it.name })
    }

    @Test
    fun uniformTopology() {
        val p = PlacementBench.placements(List(4) { 1024 })
        assertEquals(listOf("unpinned", "all (cpus 0,1,2,3)", "one core (cpu 0)"), p.map { it.name })
    }

    @Test
    fun cpuMaskAndPinning() {
        assertEquals("80", cpuMask(setOf(7)))
        assertEquals("78", cpuMask(setOf(3, 4, 5, 6)))
        assertEquals("100000000", cpuMask(setOf(32)))
        val c = HostCommand(listOf("/x/libproot.so", "-r", "/r"), mapOf("A" to "1"))
        assertEquals(listOf(TASKSET, "7", "/x/libproot.so", "-r", "/r"), c.pinnedTo(setOf(0, 1, 2)).argv)
        assertEquals(c, c.pinnedTo(null))
    }

    @Test
    fun parsesBenchOutput() {
        val out = """
            noise
            {"cpus_allowed":"3-6","op":"affinity"}
            {"n":5000,"op":"stat","p50_us":124.6,"p99_us":196.3}
            {"n":50,"op":"exec","p50_us":5207.7,"p99_us":7128.1}
            {"broken
        """.trimIndent()
        val (allowed, ops) = PlacementBench.parse(out)
        assertEquals("3-6", allowed)
        assertEquals(listOf(BenchOp("stat", 5000, 124.6, 196.3), BenchOp("exec", 50, 5207.7, 7128.1)), ops)
    }

    @Test
    fun summaryPairsNativeAndProot() {
        fun run(mode: String, p50: Double) = PlacementRun("unpinned", null, mode, 0, 1, "0-7", listOf(BenchOp("stat", 1, p50, p50)), "")
        assertEquals(listOf("unpinned: stat 0.8 → 124.6 µs"), PlacementBench.summary(listOf(run("native", 0.8), run("proot", 124.6))))
    }
}
