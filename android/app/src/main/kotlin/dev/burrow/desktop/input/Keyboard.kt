package dev.burrow.desktop.input

import android.view.KeyCharacterMap
import android.view.KeyEvent

/** An XKB layout and variant (RMLVO), as the compositor takes it. */
data class XkbLayout(val layout: String, val variant: String = "")

/**
 * Finds the XKB layout of a physical keyboard from its Android `KeyCharacterMap` (SPEC §6.8).
 * The layout the user picked in Settings is not public API, but its character map is: the
 * characters a few key codes produce identify the common layouts. Anything unknown is `us`.
 */
object KeyboardLayouts {
    /** [charFor] is `KeyCharacterMap.get(keyCode, metaState)`. */
    fun detect(charFor: (keyCode: Int, meta: Int) -> Int): XkbLayout {
        fun c(keyCode: Int, meta: Int = 0): Char {
            val v = charFor(keyCode, meta)
            return if (v <= 0 || v and KeyCharacterMap.COMBINING_ACCENT != 0) '\u0000' else v.toChar()
        }
        val semicolon = c(KeyEvent.KEYCODE_SEMICOLON)
        val apostrophe = c(KeyEvent.KEYCODE_APOSTROPHE)
        return when {
            // AZERTY: digits need Shift.
            c(KeyEvent.KEYCODE_1) == '&' -> if (c(KeyEvent.KEYCODE_6) == '§') XkbLayout("be") else XkbLayout("fr")
            semicolon == 'ö' && apostrophe == 'ä' -> when {
                c(KeyEvent.KEYCODE_LEFT_BRACKET) == 'å' -> XkbLayout("se")
                c(KeyEvent.KEYCODE_MINUS) == 'ß' || c(KeyEvent.KEYCODE_SLASH) == 'ß' -> XkbLayout("de")
                else -> XkbLayout("ch")
            }
            semicolon == 'ø' -> XkbLayout("no")
            semicolon == 'æ' -> XkbLayout("dk")
            semicolon == 'ñ' -> XkbLayout("es")
            semicolon == 'ò' -> XkbLayout("it")
            semicolon == 'ç' -> XkbLayout("pt")
            c(KeyEvent.KEYCODE_3, KeyEvent.META_SHIFT_ON) == '£' -> XkbLayout("gb")
            else -> XkbLayout("us")
        }
    }
}

/** What to do with a hardware key event. */
sealed interface KeyRoute {
    /** Send to the compositor as this evdev code. */
    data class Send(val evdev: Int, val pressed: Boolean) : KeyRoute
    /** Ours, but nothing to send (Android's auto-repeat: clients repeat from `repeat_info`). */
    data object Swallow : KeyRoute
    /** Not ours: Android handles it (soft keys, volume, power, navigation without a scan code). */
    data object System : KeyRoute
}

object KeyFilter {
    /** Keys that stay with Android even from a physical keyboard. */
    private val systemKeys = setOf(
        KeyEvent.KEYCODE_VOLUME_UP, KeyEvent.KEYCODE_VOLUME_DOWN, KeyEvent.KEYCODE_VOLUME_MUTE,
        KeyEvent.KEYCODE_POWER, KeyEvent.KEYCODE_SLEEP, KeyEvent.KEYCODE_WAKEUP,
        KeyEvent.KEYCODE_BRIGHTNESS_UP, KeyEvent.KEYCODE_BRIGHTNESS_DOWN, KeyEvent.KEYCODE_HOME,
        KeyEvent.KEYCODE_APP_SWITCH,
    )

    /**
     * Routes one key event. `KeyEvent.getScanCode()` is the Linux evdev code for physical
     * keyboards (SPEC §6.8); events without one (IME, virtual navigation keys) go to Android.
     */
    fun route(scanCode: Int, keyCode: Int, action: Int, repeatCount: Int, virtualDevice: Boolean): KeyRoute = when {
        virtualDevice || scanCode <= 0 || keyCode in systemKeys -> KeyRoute.System
        action == KeyEvent.ACTION_DOWN && repeatCount > 0 -> KeyRoute.Swallow
        action == KeyEvent.ACTION_DOWN -> KeyRoute.Send(scanCode, true)
        action == KeyEvent.ACTION_UP -> KeyRoute.Send(scanCode, false)
        else -> KeyRoute.Swallow
    }
}
