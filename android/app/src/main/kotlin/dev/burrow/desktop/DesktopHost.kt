package dev.burrow.desktop

import dev.burrow.jni.BurrowDisplay
import dev.burrow.jni.InputRing
import dev.burrow.runtime.BurrowRuntime
import dev.burrow.runtime.LogSource
import dev.burrow.runtime.Shell
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * The Plasma session's host compositor, one per process (SPEC §6.1, §6.13). It outlives
 * [DisplayActivity]: the activity only attaches its surface and feeds input, so Back, Home or
 * a recreated activity leave the session running, and opening the desktop again reattaches.
 * The compositor stops when the session ends (logout, Stop, or a crash).
 */
object DesktopHost {
    /** The input ring the compositor reads; it lives as long as the compositor. */
    val ring = InputRing()

    @Volatile var handle = 0L
        private set
    var shell: Shell? = null
        private set

    private val _running = MutableStateFlow(false)
    /** True from [start] until the compositor is stopped. */
    val running: StateFlow<Boolean> = _running.asStateFlow()

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var watch: Job? = null

    /** Records a compositor just started for [shell], and stops it when its session ends. */
    fun adopt(runtime: BurrowRuntime, handle: Long, shell: Shell) {
        this.handle = handle
        this.shell = shell
        _running.value = true
        watch?.cancel()
        watch = scope.launch {
            // The session starts in the foreground service a moment later; if it never does
            // (another job was running), the compositor is not left behind.
            val started = withTimeoutOrNull(30_000) { runtime.desktop.first { it } }
            if (started == null) {
                runtime.logs.append(LogSource.HOST, "desktop: the session did not start, stopping the compositor")
            } else {
                runtime.desktop.first { !it }
            }
            stopCompositor(runtime)
        }
    }

    private fun stopCompositor(runtime: BurrowRuntime) {
        val h = handle
        if (h == 0L) return
        handle = 0L
        shell = null
        _running.value = false
        BurrowDisplay.stop(h)
        runtime.logs.append(LogSource.HOST, "desktop: session ended, compositor stopped")
    }
}
