package dev.burrow.desktop.input

import android.view.MotionEvent
import android.view.PointerIcon
import dev.burrow.jni.InputSink

/** Android event times are `uptimeMillis`; Wayland carries 32-bit milliseconds. */
internal fun wlTime(t: Long): Int = t.toInt()

/** One mouse or physical-touchpad `MotionEvent` (or one historical sample of it). */
data class MouseSample(
    val action: Int,
    val buttonState: Int,
    val x: Float,
    val y: Float,
    val time: Long,
    val vscroll: Float = 0f,
    val hscroll: Float = 0f,
    val classification: Int = MotionEvent.CLASSIFICATION_NONE,
)

/**
 * Mouse and physical touchpad (SPEC §6.8): absolute position, buttons from the button state
 * (each change once, whichever of DOWN/BUTTON_PRESS carried it), wheel scroll with 120-per-notch
 * detents, and the touchpad's two-finger swipe (Android 14+ classification) as finger scroll
 * that follows the system's scroll direction setting. [scale] converts the 15-logical-pixel
 * wheel step to physical pixels.
 */
class MouseInput(var scale: Float) {
    private var buttons = 0
    private var lastX = Float.NaN
    private var lastY = Float.NaN
    private var swipe: Pair<Float, Float>? = null

    fun onEvent(e: MouseSample, sink: InputSink) {
        val t = wlTime(e.time)
        if (e.classification == MotionEvent.CLASSIFICATION_TWO_FINGER_SWIPE) {
            when (e.action) {
                MotionEvent.ACTION_DOWN -> swipe = e.x to e.y
                MotionEvent.ACTION_MOVE -> swipe?.let { (sx, sy) ->
                    sink.axis(-(e.x - sx), -(e.y - sy), 0, 0, InputSink.SCROLL_FINGER, t)
                    swipe = e.x to e.y
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    if (swipe != null) sink.axis(0f, 0f, 0, 0, InputSink.SCROLL_FINGER, t)
                    swipe = null
                }
            }
            return
        }
        if (e.classification == MotionEvent.CLASSIFICATION_PINCH) return
        if (e.action == MotionEvent.ACTION_HOVER_EXIT) return
        if (e.x != lastX || e.y != lastY) {
            sink.motion(e.x, e.y, false, t)
            lastX = e.x
            lastY = e.y
        }
        if (e.action == MotionEvent.ACTION_SCROLL) {
            if (e.vscroll != 0f || e.hscroll != 0f) {
                sink.axis(
                    e.hscroll * WHEEL_STEP * scale, -e.vscroll * WHEEL_STEP * scale,
                    Math.round(e.hscroll * 120), Math.round(-e.vscroll * 120), InputSink.SCROLL_WHEEL, t,
                )
            }
            return
        }
        val changed = buttons xor e.buttonState
        for ((bit, code) in BUTTONS) {
            if (changed and bit != 0) sink.button(code, e.buttonState and bit != 0, t)
        }
        buttons = e.buttonState
    }

    companion object {
        /** libinput's wheel step in logical pixels. */
        const val WHEEL_STEP = 15f
        private val BUTTONS = listOf(
            MotionEvent.BUTTON_PRIMARY to InputSink.BTN_LEFT,
            MotionEvent.BUTTON_SECONDARY to InputSink.BTN_RIGHT,
            MotionEvent.BUTTON_TERTIARY to InputSink.BTN_MIDDLE,
            MotionEvent.BUTTON_BACK to InputSink.BTN_SIDE,
            MotionEvent.BUTTON_FORWARD to InputSink.BTN_EXTRA,
        )
    }
}

/** Wayland cursor names (CSS) → system pointer types, for clients that name a shape. */
object CursorIcons {
    fun typeFor(name: String): Int = when (name) {
        "default", "left_ptr", "arrow" -> PointerIcon.TYPE_ARROW
        "text" -> PointerIcon.TYPE_TEXT
        "vertical-text" -> PointerIcon.TYPE_VERTICAL_TEXT
        "pointer", "hand", "hand2" -> PointerIcon.TYPE_HAND
        "crosshair" -> PointerIcon.TYPE_CROSSHAIR
        "wait", "progress", "watch" -> PointerIcon.TYPE_WAIT
        "help" -> PointerIcon.TYPE_HELP
        "context-menu" -> PointerIcon.TYPE_CONTEXT_MENU
        "cell" -> PointerIcon.TYPE_CELL
        "copy" -> PointerIcon.TYPE_COPY
        "alias" -> PointerIcon.TYPE_ALIAS
        "grab" -> PointerIcon.TYPE_GRAB
        "grabbing" -> PointerIcon.TYPE_GRABBING
        "move", "all-scroll" -> PointerIcon.TYPE_ALL_SCROLL
        "no-drop", "not-allowed" -> PointerIcon.TYPE_NO_DROP
        "zoom-in" -> PointerIcon.TYPE_ZOOM_IN
        "zoom-out" -> PointerIcon.TYPE_ZOOM_OUT
        "ew-resize", "e-resize", "w-resize", "col-resize" -> PointerIcon.TYPE_HORIZONTAL_DOUBLE_ARROW
        "ns-resize", "n-resize", "s-resize", "row-resize" -> PointerIcon.TYPE_VERTICAL_DOUBLE_ARROW
        "nesw-resize", "ne-resize", "sw-resize" -> PointerIcon.TYPE_TOP_RIGHT_DIAGONAL_DOUBLE_ARROW
        "nwse-resize", "nw-resize", "se-resize" -> PointerIcon.TYPE_TOP_LEFT_DIAGONAL_DOUBLE_ARROW
        else -> PointerIcon.TYPE_ARROW
    }
}
