package dev.burrow.runtime

import java.io.File

/**
 * Finds the pid of a child this process just started. `java.lang.Process.pid()` needs API 37.2
 * (minSdk is 37), and a fork's pid is in /proc anyway: the child of [parent] that was not there
 * before the start. Should several have appeared, the one whose `comm` is one of the started
 * executables' names (a fork still has the app's name until it execs; `taskset` execs proot
 * in the same process).
 */
internal class ChildProcesses(private val procRoot: File = File("/proc"), private val parent: Int = android.os.Process.myPid()) {
    /** The children of [parent] now, by pid → comm. */
    fun snapshot(): Map<Int, String> = buildMap {
        for (dir in procRoot.listFiles().orEmpty()) {
            val pid = dir.name.toIntOrNull() ?: continue
            val stat = runCatching { File(dir, "stat").readText() }.getOrNull() ?: continue
            val (comm, ppid) = parseStat(stat) ?: continue
            if (ppid == parent) put(pid, comm)
        }
    }

    /** The child started since [before] (running one of [argv]'s executables if several), or null. */
    fun started(before: Map<Int, String>, argv: List<String>): Int? {
        val new = snapshot().filterKeys { it !in before }
        if (new.size <= 1) return new.keys.firstOrNull()
        val names = argv.map { File(it).name.take(15) }.toSet()   // TASK_COMM_LEN - 1
        return new.filterValues { it in names }.keys.maxOrNull()
    }

    internal companion object {
        /** comm and ppid from a `/proc/<pid>/stat` line (comm may hold spaces and parentheses). */
        fun parseStat(stat: String): Pair<String, Int>? {
            val open = stat.indexOf('(')
            val close = stat.lastIndexOf(')')
            if (open < 0 || close < open) return null
            val rest = stat.substring(close + 1).trim().split(' ')
            return stat.substring(open + 1, close) to (rest.getOrNull(1)?.toIntOrNull() ?: return null)
        }
    }
}
