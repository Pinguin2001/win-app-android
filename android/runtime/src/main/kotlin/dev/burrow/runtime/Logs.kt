package dev.burrow.runtime

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Where a log line came from (SPEC §6.1 Logs screen: host native code, runtime, guest session). */
enum class LogSource { HOST, RUNTIME, GUEST }

data class LogLine(val seq: Long, val timeMillis: Long, val source: LogSource, val text: String)

/**
 * Ring buffer of the most recent [capacity] log lines, observable as a [StateFlow].
 * Thread-safe; appends are cheap (no I/O). [mirror] receives every line too (logcat in the app).
 */
class LogBuffer(
    private val capacity: Int = 5000,
    private val clock: () -> Long = System::currentTimeMillis,
    private val mirror: (LogLine) -> Unit = {},
) {
    private val ring = ArrayDeque<LogLine>(capacity)
    private var nextSeq = 0L
    private val _lines = MutableStateFlow<List<LogLine>>(emptyList())
    val lines: StateFlow<List<LogLine>> = _lines.asStateFlow()

    fun append(source: LogSource, text: String) {
        val line: LogLine
        synchronized(ring) {
            line = LogLine(nextSeq++, clock(), source, text)
            if (ring.size == capacity) ring.removeFirst()
            ring.addLast(line)
            _lines.value = ring.toList()
        }
        mirror(line)
    }

    fun clear() = synchronized(ring) {
        ring.clear()
        _lines.value = emptyList()
    }

    /** Plain text for *Share logs*. */
    fun export(filter: Set<LogSource> = LogSource.entries.toSet()): String =
        lines.value.filter { it.source in filter }.joinToString("\n") { "${it.timeMillis} ${it.source} ${it.text}" }
}
