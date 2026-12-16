package dev.burrow.jni

/**
 * Host-side helpers of the guest session (SPEC §6.3, §6.9) in `libburrow_host.so`
 * (Rust `burrow-android/src/session.rs`): the agent's control socket and the fake `/proc`
 * refresher. Each start returns a handle; [close] releases it.
 */
object BurrowSession {
    init {
        System.loadLibrary("burrow_host")
    }

    /** Listens for `burrow-agent` on the Unix socket [path] (its directory is created). Throws if it cannot bind. */
    @JvmStatic external fun agentListen(path: String, version: String): Long

    /**
     * The agent's state as JSON: `connected`, `agentVersion`, `refused`, `readyMs` (SessionReady:
     * agent start → plasmashell on the bus) and `exited` (SessionExited code); null fields are unset.
     */
    @JvmStatic external fun agentState(handle: Long): String

    /** Asks the session to log out (RequestStop); false if no agent is connected. */
    @JvmStatic external fun agentRequestStop(handle: Long): Boolean

    /** Writes the fake `/proc` files into [dir] now and every 2 s until [close]. */
    @JvmStatic external fun fakeProcStart(dir: String, ncpu: Int, kernelRelease: String, uptimeSeconds: Double): Long

    /** Closes an agent socket or stops a fake `/proc` refresher. */
    @JvmStatic external fun close(handle: Long)
}
