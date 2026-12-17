package dev.burrow.runtime

/**
 * Android's phantom-process limit (SPEC §6.3, ADR-0013): with it on, Android 12+ kills child
 * processes beyond 32 across all apps, which a Plasma session (15–40 processes) runs into.
 * The proot desktop only starts with it off. Developer options → *Disable child process
 * restrictions* and the adb command below both set [SETTING] to `false`.
 */
enum class PhantomLimit {
    ON, OFF;

    companion object {
        const val SETTING = "settings_enable_monitor_phantom_procs"
        const val ADB_COMMAND = "adb shell settings put global $SETTING false"

        /** The limit from the raw `Settings.Global` value; unset means Android's default, on. */
        fun of(raw: String?): PhantomLimit = when (raw?.trim()?.lowercase()) {
            "false", "0" -> OFF
            else -> ON
        }
    }
}
