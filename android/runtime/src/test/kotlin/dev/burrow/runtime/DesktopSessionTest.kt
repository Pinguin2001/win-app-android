package dev.burrow.runtime

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.util.Locale

class DesktopSessionTest {
    @Test fun shellPreferenceDefaultsToDesktop() {
        assertEquals(Shell.DESKTOP, Shell.resolve(null, 400))
        assertEquals(Shell.DESKTOP, Shell.resolve("desktop", 400))
        assertEquals(Shell.MOBILE, Shell.resolve("mobile", 800))
        assertEquals(Shell.DESKTOP, Shell.resolve("auto", 800))
        assertEquals(Shell.MOBILE, Shell.resolve("auto", 411))
        assertEquals(Shell.DESKTOP, Shell.resolve("something old", 411))
    }

    @Test fun guestEnvironmentMatchesAppendixD() {
        val env = DesktopSession.guestEnv(Shell.DESKTOP, Locale.GERMANY, "Europe/Berlin", 7)
        assertEquals(
            mapOf(
                "XDG_RUNTIME_DIR" to "/run/user/1000",
                "WAYLAND_DISPLAY" to "burrow-0",
                "BURROW_CONTROL" to "/run/user/1000/burrow/control.sock",
                "BURROW_SHELL" to "desktop",
                "LANG" to "de_DE.UTF-8",
                "TZ" to "Europe/Berlin",
                "LP_NUM_THREADS" to "7",
                "BURROW_GPU_TIER" to "S",
            ),
            env,
        )
        assertEquals("1", DesktopSession.guestEnv(Shell.MOBILE, Locale.US, "UTC", 0)["LP_NUM_THREADS"])
    }

    @Test fun keyboardLayoutGoesToTheGuestOnlyWhenValid() {
        val de = DesktopSession.guestEnv(Shell.DESKTOP, Locale.GERMANY, "UTC", 4, XkbKeyboard("de"))
        assertEquals("de", de["BURROW_XKB_LAYOUT"])
        assertEquals("", de["BURROW_XKB_VARIANT"])
        val ch = DesktopSession.guestEnv(Shell.DESKTOP, Locale.GERMANY, "UTC", 4, XkbKeyboard("ch", "de_nodeadkeys"))
        assertEquals("de_nodeadkeys", ch["BURROW_XKB_VARIANT"])
        assertNull(DesktopSession.guestEnv(Shell.DESKTOP, Locale.US, "UTC", 4)["BURROW_XKB_LAYOUT"])
        assertNull(DesktopSession.guestEnv(Shell.DESKTOP, Locale.US, "UTC", 4, XkbKeyboard("de; rm"))["BURROW_XKB_LAYOUT"])
    }

    @Test fun posixLocaleNeedsLanguageAndRegion() {
        assertEquals("en_US.UTF-8", DesktopSession.posixLocale(Locale.US))
        assertEquals("C.UTF-8", DesktopSession.posixLocale(Locale.GERMAN))
        assertEquals("C.UTF-8", DesktopSession.posixLocale(Locale.ROOT))
        assertEquals("C.UTF-8", DesktopSession.posixLocale(Locale.forLanguageTag("es-419")))
    }

    @Test fun resolvConfListsAtMostThreeServers() {
        val text = DesktopSession.resolvConf(listOf("192.168.1.1", "fe80::1%wlan0", "192.168.1.1", "8.8.8.8", "9.9.9.9"), "fritz.box,lan")
        assertEquals(
            "# Written by Burrow from Android's active network; rewritten when it changes.\n" +
                "nameserver 192.168.1.1\nnameserver fe80::1%wlan0\nnameserver 8.8.8.8\nsearch fritz.box lan\n",
            text,
        )
    }

    @Test fun agentStateParsesTheNativeJson() {
        val s = AgentState.parse("""{"agentVersion":"0.1.0","connected":true,"exited":null,"readyMs":1234,"refused":false}""")!!
        assertEquals(AgentState(true, "0.1.0", false, 1234, null), s)
        assertNull(AgentState.parse(""))
    }
}
