package dev.burrow.runtime

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * The Hidden → Frozen part of the session lifecycle (SPEC §6.13). While the desktop is not
 * visible the session keeps running (no frames are drawn, the compositor is detached), and
 * after [delayMillis] hidden its processes are stopped. They are continued as soon as the
 * desktop is visible again, or before the session is stopped (a frozen session cannot log
 * out).
 *
 * Every event only updates the wanted state; one step at a time (a mutex) then freezes or
 * thaws until the processes match it. So a return to the desktop while a freeze is still in
 * progress ends thawed. [freeze] and [thaw] return how many guest processes they stopped or
 * continued, or -1 when they failed. Call everything from [scope]'s thread (the main thread).
 */
class SessionFreezer(
    private val scope: CoroutineScope,
    private val delayMillis: Long,
    private val freeze: suspend () -> Int,
    private val thaw: suspend () -> Int,
    private val log: (String) -> Unit,
) {
    private val step = Mutex()
    private var timer: Job? = null
    private var running = false
    private var visible = true
    private var expired = false

    /** Whether the guest processes are stopped right now. */
    var frozen = false
        private set

    /** A session started ([running] true) or ended (false). An ended session is never thawed. */
    fun sessionRunning(running: Boolean) {
        this.running = running
        if (!running) {
            cancelTimer()
            frozen = false
        } else if (!visible) {
            arm()
        }
        reconcile("")
    }

    /** The desktop became visible or hidden (the activity's onStart / onStop). */
    fun visible(visible: Boolean) {
        if (visible == this.visible) return
        this.visible = visible
        if (visible) {
            cancelTimer()
        } else if (running) {
            log("desktop: hidden; the session keeps running and freezes after ${minutes()} min")
            arm()
        }
        reconcile("the desktop is visible again")
    }

    /** Before a stop: a frozen session must run to log out. */
    fun beforeStop(): Job {
        cancelTimer()
        return reconcile("stopping")
    }

    private fun minutes() = delayMillis / 60_000.0

    private fun cancelTimer() {
        timer?.cancel()
        timer = null
        expired = false
    }

    private fun arm() {
        cancelTimer()
        timer = scope.launch {
            delay(delayMillis)
            expired = true
            reconcile("")
        }
    }

    private fun reconcile(why: String): Job = scope.launch {
        step.withLock {
            val want = running && !visible && expired
            when {
                want && !frozen -> {
                    val n = freeze()
                    if (n >= 0) {
                        frozen = true
                        log("desktop: frozen after ${minutes()} min hidden ($n guest processes stopped)")
                    } else {
                        log("desktop: could not freeze the session")
                    }
                }
                !want && frozen -> {
                    frozen = false
                    if (running) {
                        val n = thaw()
                        log(if (n >= 0) "desktop: thawed, $why ($n guest processes continued)" else "desktop: thaw failed ($why)")
                    }
                }
            }
        }
    }
}
