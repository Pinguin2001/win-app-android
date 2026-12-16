package dev.burrow.desktop.input

import android.view.KeyEvent
import org.junit.Assert.assertEquals
import org.junit.Test

class KeyboardTest {
    /** A character map: base characters by key code, plus shifted ones. */
    private fun map(base: Map<Int, Char>, shift: Map<Int, Char> = emptyMap()): (Int, Int) -> Int = { code, meta ->
        val table = if (meta and KeyEvent.META_SHIFT_ON != 0) shift else base
        table[code]?.code ?: 0
    }

    private val usBase = mapOf(
        KeyEvent.KEYCODE_SEMICOLON to ';', KeyEvent.KEYCODE_APOSTROPHE to '\'', KeyEvent.KEYCODE_LEFT_BRACKET to '[',
        KeyEvent.KEYCODE_MINUS to '-', KeyEvent.KEYCODE_SLASH to '/', KeyEvent.KEYCODE_1 to '1', KeyEvent.KEYCODE_6 to '6',
    )

    @Test
    fun germanQwertz() {
        val de = usBase + mapOf(
            KeyEvent.KEYCODE_SEMICOLON to 'ö', KeyEvent.KEYCODE_APOSTROPHE to 'ä', KeyEvent.KEYCODE_LEFT_BRACKET to 'ü',
            KeyEvent.KEYCODE_MINUS to 'ß',
        )
        assertEquals(XkbLayout("de"), KeyboardLayouts.detect(map(de)))
        // Some maps put ß on the slash key code instead.
        val deSlash = de + mapOf(KeyEvent.KEYCODE_MINUS to '-', KeyEvent.KEYCODE_SLASH to 'ß')
        assertEquals(XkbLayout("de"), KeyboardLayouts.detect(map(deSlash)))
    }

    @Test
    fun otherLayouts() {
        assertEquals(XkbLayout("us"), KeyboardLayouts.detect(map(usBase)))
        assertEquals(XkbLayout("us"), KeyboardLayouts.detect { _, _ -> 0 })
        assertEquals(XkbLayout("gb"), KeyboardLayouts.detect(map(usBase, mapOf(KeyEvent.KEYCODE_3 to '£'))))
        assertEquals(XkbLayout("fr"), KeyboardLayouts.detect(map(usBase + mapOf(KeyEvent.KEYCODE_1 to '&', KeyEvent.KEYCODE_6 to '-'))))
        assertEquals(XkbLayout("be"), KeyboardLayouts.detect(map(usBase + mapOf(KeyEvent.KEYCODE_1 to '&', KeyEvent.KEYCODE_6 to '§'))))
        val nordic = usBase + mapOf(KeyEvent.KEYCODE_SEMICOLON to 'ö', KeyEvent.KEYCODE_APOSTROPHE to 'ä')
        assertEquals(XkbLayout("se"), KeyboardLayouts.detect(map(nordic + mapOf(KeyEvent.KEYCODE_LEFT_BRACKET to 'å'))))
        assertEquals(XkbLayout("ch"), KeyboardLayouts.detect(map(nordic + mapOf(KeyEvent.KEYCODE_LEFT_BRACKET to 'ü', KeyEvent.KEYCODE_MINUS to '\''))))
        assertEquals(XkbLayout("es"), KeyboardLayouts.detect(map(usBase + mapOf(KeyEvent.KEYCODE_SEMICOLON to 'ñ'))))
        assertEquals(XkbLayout("it"), KeyboardLayouts.detect(map(usBase + mapOf(KeyEvent.KEYCODE_SEMICOLON to 'ò'))))
        assertEquals(XkbLayout("no"), KeyboardLayouts.detect(map(usBase + mapOf(KeyEvent.KEYCODE_SEMICOLON to 'ø'))))
        assertEquals(XkbLayout("dk"), KeyboardLayouts.detect(map(usBase + mapOf(KeyEvent.KEYCODE_SEMICOLON to 'æ'))))
        assertEquals(XkbLayout("pt"), KeyboardLayouts.detect(map(usBase + mapOf(KeyEvent.KEYCODE_SEMICOLON to 'ç'))))
    }

    @Test
    fun keyRouting() {
        val down = KeyEvent.ACTION_DOWN
        val up = KeyEvent.ACTION_UP
        assertEquals(KeyRoute.Send(30, true), KeyFilter.route(30, KeyEvent.KEYCODE_A, down, 0, false))
        assertEquals(KeyRoute.Send(30, false), KeyFilter.route(30, KeyEvent.KEYCODE_A, up, 0, false))
        // German keyboards: scan code 21 (KEY_Y) reports KEYCODE_Z; the scan code is what is sent.
        assertEquals(KeyRoute.Send(21, true), KeyFilter.route(21, KeyEvent.KEYCODE_Z, down, 0, false))
        assertEquals(KeyRoute.Swallow, KeyFilter.route(30, KeyEvent.KEYCODE_A, down, 3, false))
        assertEquals(KeyRoute.System, KeyFilter.route(0, KeyEvent.KEYCODE_BACK, down, 0, false))
        assertEquals(KeyRoute.System, KeyFilter.route(158, KeyEvent.KEYCODE_BACK, down, 0, true))
        assertEquals(KeyRoute.System, KeyFilter.route(115, KeyEvent.KEYCODE_VOLUME_UP, down, 0, false))
        assertEquals(KeyRoute.Send(125, true), KeyFilter.route(125, KeyEvent.KEYCODE_META_LEFT, down, 0, false))
        assertEquals(KeyRoute.Send(1, true), KeyFilter.route(1, KeyEvent.KEYCODE_ESCAPE, down, 0, false))
    }
}
