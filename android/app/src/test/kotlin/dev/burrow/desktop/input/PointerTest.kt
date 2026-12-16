package dev.burrow.desktop.input

import android.view.MotionEvent
import android.view.PointerIcon
import dev.burrow.jni.InputSink
import org.junit.Assert.assertEquals
import org.junit.Test

class PointerTest {
    private val sink = RecordingSink()
    private val mouse = MouseInput(scale = 2f)

    private fun ev(action: Int, buttons: Int, x: Float, y: Float, vs: Float = 0f, hs: Float = 0f, cls: Int = MotionEvent.CLASSIFICATION_NONE) =
        mouse.onEvent(MouseSample(action, buttons, x, y, 1000, vs, hs, cls), sink)

    @Test
    fun hoverClickAndDragEachButtonChangeOnce() {
        ev(MotionEvent.ACTION_HOVER_MOVE, 0, 10f, 20f)
        ev(MotionEvent.ACTION_DOWN, MotionEvent.BUTTON_PRIMARY, 10f, 20f)
        ev(MotionEvent.ACTION_BUTTON_PRESS, MotionEvent.BUTTON_PRIMARY, 10f, 20f)
        ev(MotionEvent.ACTION_MOVE, MotionEvent.BUTTON_PRIMARY, 15f, 20f)
        ev(MotionEvent.ACTION_BUTTON_RELEASE, 0, 15f, 20f)
        ev(MotionEvent.ACTION_UP, 0, 15f, 20f)
        assertEquals(listOf("motion 10,20", "button 272 down", "motion 15,20", "button 272 up"), sink.take())
    }

    @Test
    fun rightMiddleBackForward() {
        ev(MotionEvent.ACTION_BUTTON_PRESS, MotionEvent.BUTTON_SECONDARY or MotionEvent.BUTTON_TERTIARY, 0f, 0f)
        ev(MotionEvent.ACTION_BUTTON_RELEASE, MotionEvent.BUTTON_BACK or MotionEvent.BUTTON_FORWARD, 0f, 0f)
        assertEquals(
            listOf("motion 0,0", "button 273 down", "button 274 down", "button 273 up", "button 274 up", "button 275 down", "button 276 down"),
            sink.take(),
        )
    }

    @Test
    fun wheelIsFifteenLogicalPixelsPerNotchWithV120() {
        ev(MotionEvent.ACTION_SCROLL, 0, 5f, 5f, vs = -1f)
        ev(MotionEvent.ACTION_SCROLL, 0, 5f, 5f, hs = 0.5f)
        // Wheel down (vscroll -1) is +dy in Wayland; physical pixels at scale 2.
        assertEquals(listOf("motion 5,5", "axis 0,30 v120 0,120 src 0", "axis 15,0 v120 60,0 src 0"), sink.take())
    }

    @Test
    fun touchpadTwoFingerSwipeScrollsWithTheFingersAndStops() {
        val swipe = MotionEvent.CLASSIFICATION_TWO_FINGER_SWIPE
        ev(MotionEvent.ACTION_DOWN, 0, 100f, 100f, cls = swipe)
        ev(MotionEvent.ACTION_MOVE, 0, 100f, 80f, cls = swipe)
        ev(MotionEvent.ACTION_UP, 0, 100f, 80f, cls = swipe)
        assertEquals(listOf("axis 0,20 v120 0,0 src ${InputSink.SCROLL_FINGER}", "axis 0,0 v120 0,0 src 1"), sink.take())
    }

    @Test
    fun cursorNames() {
        assertEquals(PointerIcon.TYPE_TEXT, CursorIcons.typeFor("text"))
        assertEquals(PointerIcon.TYPE_HAND, CursorIcons.typeFor("pointer"))
        assertEquals(PointerIcon.TYPE_HORIZONTAL_DOUBLE_ARROW, CursorIcons.typeFor("ew-resize"))
        assertEquals(PointerIcon.TYPE_ARROW, CursorIcons.typeFor("something-new"))
    }
}
