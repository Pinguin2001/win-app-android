package dev.burrow.runtime

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import java.util.Locale

/** The Plasma shell a session runs (SPEC §6.1 onboarding step 2; the owner chose Desktop as the default). */
enum class Shell(val key: String) {
    DESKTOP("desktop"),
    MOBILE("mobile"),
    ;

    companion object {
        const val PREF_KEY = "shell"
        const val PREF_DEFAULT = "desktop"

        /** The stored preference ("desktop", "mobile" or "auto"); auto picks Mobile below 600 dp. */
        fun resolve(pref: String?, smallestWidthDp: Int): Shell = when (pref ?: PREF_DEFAULT) {
            "mobile" -> MOBILE
            "auto" -> if (smallestWidthDp >= 600) DESKTOP else MOBILE
            else -> DESKTOP
        }
    }
}

/** What the agent reports (JSON from `BurrowSession.agentState`). */
@Serializable
data class AgentState(
    val connected: Boolean = false,
    val agentVersion: String? = null,
    val refused: Boolean = false,
    val readyMs: Long? = null,
    val exited: Int? = null,
) {
    companion object {
        private val json = Json { ignoreUnknownKeys = true }
        fun parse(s: String): AgentState? = if (s.isEmpty()) null else runCatching { json.decodeFromString(serializer(), s) }.getOrNull()
    }
}

/**
 * The guest side of a desktop session under proot (SPEC §6.3, Appendix D): where its sockets
 * live and the environment `session-start` gets. Plain functions, unit-tested on the JVM.
 */
object DesktopSession {
    const val UID = 1000
    /** Guest paths; `/run` is [RuntimePaths.run]. */
    const val GUEST_RUNTIME_DIR = "/run/user/1000"
    const val SOCKET_NAME = "burrow-0"
    const val SESSION_START = "/usr/lib/burrow/session-start"

    fun guestEnv(shell: Shell, locale: Locale, timeZone: String, renderThreads: Int): Map<String, String> = mapOf(
        "XDG_RUNTIME_DIR" to GUEST_RUNTIME_DIR,
        "WAYLAND_DISPLAY" to SOCKET_NAME,
        "BURROW_CONTROL" to "$GUEST_RUNTIME_DIR/burrow/control.sock",
        "BURROW_SHELL" to shell.key,
        "LANG" to posixLocale(locale),
        "TZ" to timeZone,
        "LP_NUM_THREADS" to renderThreads.coerceAtLeast(1).toString(),
    )

    /** `de_DE.UTF-8` for German (Germany); `C.UTF-8` when Android gives no region. */
    fun posixLocale(locale: Locale): String {
        val lang = locale.language.takeIf { it.matches(Regex("[a-z]{2,3}")) } ?: return "C.UTF-8"
        val region = locale.country.takeIf { it.matches(Regex("[A-Z]{2}")) } ?: return "C.UTF-8"
        return "${lang}_$region.UTF-8"
    }

    /** `/etc/resolv.conf` from Android's DNS servers for the active network (SPEC §6.3 DNS). */
    fun resolvConf(servers: List<String>, searchDomains: String? = null): String = buildString {
        append("# Written by Burrow from Android's active network; rewritten when it changes.\n")
        for (s in servers.distinct().take(3)) append("nameserver ").append(s).append('\n')
        searchDomains?.takeIf { it.isNotBlank() }?.let { append("search ").append(it.replace(',', ' ')).append('\n') }
    }
}
