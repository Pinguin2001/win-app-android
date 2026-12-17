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
    /** SPEC §6.13: how long the desktop stays hidden before its processes are stopped. */
    const val FREEZE_AFTER_MS = 5 * 60_000L

    const val UID = 1000
    /** Guest paths; `/run` is [RuntimePaths.run]. */
    const val GUEST_RUNTIME_DIR = "/run/user/1000"
    const val SOCKET_NAME = "burrow-0"
    const val SESSION_START = "/usr/lib/burrow/session-start"
    /** Debug APK asset: the crash reporter the diagnosis preloads into kwin_wayland. */
    const val SEGV_ASSET = "burrow-segv-arm64.so"
    const val SEGV_GUEST = "usr/local/lib/burrow-segv.so"

    /**
     * Debug builds (M3 run 2): starts kwin_wayland alone, the way the session's wrapper does,
     * and reports how it ends. In run 1 on the Tab S9 KWin died ~0.4 s after start, before its
     * crash handler, 11 times; this shows the exit status (128 + signal when killed).
     */
    val KWIN_DIAGNOSIS = """
        export XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=KDE KWIN_COMPOSE=Q QT_QUICK_BACKEND=software
        export GLIBC_TUNABLES=glibc.pthread.rseq=0 QT_LOGGING_RULES='kwin_*.debug=true;qt.qpa.*=true'
        mkdir -p "${'$'}XDG_RUNTIME_DIR" /tmp/.X11-unix /tmp/.ICE-unix; chmod 0700 "${'$'}XDG_RUNTIME_DIR"; chmod 1777 /tmp/.X11-unix /tmp/.ICE-unix
        echo "diag: $(uname -srm), $(nproc) CPUs, uid $(id -u), $(grep -c ^processor /proc/cpuinfo 2>/dev/null) in cpuinfo"
        echo "diag: open files $(ulimit -n), $(ls /proc | grep -c '^[0-9]') processes visible"
        dbus-run-session -- sh -c '
          pre=; [ -r /usr/local/lib/burrow-segv.so ] && pre=/usr/local/lib/burrow-segv.so && echo "diag: crash reporter preloaded"
          LD_PRELOAD=${'$'}pre kwin_wayland --socket diag-0 --no-lockscreen 2>&1 & p=${'$'}!
          for i in 1 2 3 4 5 6 7 8 9 10; do sleep 1; kill -0 ${'$'}p 2>/dev/null || break; done
          if kill -0 ${'$'}p 2>/dev/null; then echo "diag: kwin_wayland still running after 10 s (good)"; kill ${'$'}p; fi
          wait ${'$'}p; rc=${'$'}?
          if [ ${'$'}rc -gt 128 ]; then echo "diag: kwin_wayland exit status ${'$'}rc = killed by signal ${'$'}((rc - 128)) ($(kill -l ${'$'}((rc - 128)) 2>/dev/null))"; else echo "diag: kwin_wayland exit status ${'$'}rc"; fi
          QT_QPA_PLATFORM=offscreen kwin_wayland --version 2>&1 | head -3; echo "diag: kwin_wayland --version exit ${'$'}?"
        '
    """.trimIndent()

    fun guestEnv(
        shell: Shell, locale: Locale, timeZone: String, renderThreads: Int, keyboard: XkbKeyboard? = null,
        tier: GpuTier = GpuTier.S,
    ): Map<String, String> = buildMap {
        put("XDG_RUNTIME_DIR", GUEST_RUNTIME_DIR)
        put("WAYLAND_DISPLAY", SOCKET_NAME)
        put("BURROW_CONTROL", "$GUEST_RUNTIME_DIR/burrow/control.sock")
        put("BURROW_SHELL", shell.key)
        put("LANG", posixLocale(locale))
        put("TZ", timeZone)
        put("LP_NUM_THREADS", renderThreads.coerceAtLeast(1).toString())
        // session-start checks G1 (Zink on Turnip) and falls back to S itself (ADR-0014).
        put("BURROW_GPU_TIER", tier.name)
        // session-start writes it into kxkbrc: nested KWin applies its own keymap (§6.8).
        keyboard?.takeIf { it.isValid() }?.let {
            put("BURROW_XKB_LAYOUT", it.layout)
            put("BURROW_XKB_VARIANT", it.variant)
        }
    }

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

/** The XKB layout of the attached keyboard (SPEC §6.8), handed to Plasma at session start. */
data class XkbKeyboard(val layout: String, val variant: String = "") {
    /** Plain XKB names only: they end up in a config file and on a command line. */
    fun isValid(): Boolean = layout.matches(XKB_NAME) && (variant.isEmpty() || variant.matches(XKB_NAME))

    override fun toString(): String = if (variant.isEmpty()) layout else "$layout($variant)"

    private companion object {
        val XKB_NAME = Regex("[a-z0-9_-]{1,32}")
    }
}
