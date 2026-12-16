package dev.burrow.desktop.input

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class XkbDataTest {
    @get:Rule val tmp = TemporaryFolder()

    private fun assets(version: String): XkbData {
        val files = mapOf("xkb/VERSION" to version, "xkb/rules/evdev" to "rules", "xkb/symbols/de" to "de")
        val dirs = mapOf("xkb" to arrayOf("VERSION", "rules", "symbols"), "xkb/rules" to arrayOf("evdev"), "xkb/symbols" to arrayOf("de"))
        return XkbData({ dirs[it] ?: emptyArray() }, { files.getValue(it).byteInputStream() })
    }

    @Test
    fun installsOncePerVersion() {
        val target = File(tmp.root, "xkb")
        assertEquals(target, assets("2.48-1").install(target))
        assertEquals("de", File(target, "symbols/de").readText())
        File(target, "symbols/de").writeText("changed")
        assets("2.48-1").install(target)
        assertEquals("changed", File(target, "symbols/de").readText())
        assets("2.49-1").install(target)
        assertEquals("de", File(target, "symbols/de").readText())
        assertFalse(File(tmp.root, "xkb.tmp").exists())
    }
}
