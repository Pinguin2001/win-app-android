package dev.burrow.runtime

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ChildProcessesTest {
    @get:Rule val tmp = TemporaryFolder()

    private fun proc(pid: Int, comm: String, ppid: Int) {
        val dir = tmp.root.resolve("$pid").also { it.mkdirs() }
        dir.resolve("stat").writeText("$pid ($comm) S $ppid $pid $pid 0 -1 4194560\n")
    }

    @Test fun parsesCommWithSpacesAndParentheses() {
        assertEquals("a (b) c" to 42, ChildProcesses.parseStat("7 (a (b) c) R 42 7 7 0"))
        assertNull(ChildProcesses.parseStat("garbage"))
    }

    @Test fun findsTheNewChildRunningTheExecutable() {
        proc(100, "app_process64", 1)
        proc(200, "libproot.so", 100)      // an earlier job's proot
        val children = ChildProcesses(tmp.root, 100)
        val before = children.snapshot()
        assertEquals(mapOf(200 to "libproot.so"), before)
        proc(300, "sh", 100)               // another child
        proc(301, "libproot.so", 100)      // the one just started
        proc(302, "libproot.so", 999)      // someone else's
        val argv = listOf("/system/bin/taskset", "f0", "/data/app/x/lib/arm64/libproot.so")
        assertEquals(301, children.started(before, argv))
        assertNull(children.started(before, listOf("/bin/other")))
    }

    @Test fun aSingleNewChildIsTakenWhateverItsName() {
        proc(100, "app_process64", 1)
        val children = ChildProcesses(tmp.root, 100)
        val before = children.snapshot()
        proc(400, "app_process64", 100)    // forked, not exec'd yet
        assertEquals(400, children.started(before, listOf("/x/libproot.so")))
    }
}
