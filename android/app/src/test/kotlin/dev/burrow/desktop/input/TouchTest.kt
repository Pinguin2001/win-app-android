package dev.burrow.desktop.input

import android.view.MotionEvent.ACTION_CANCEL
import android.view.MotionEvent.ACTION_DOWN
import android.view.MotionEvent.ACTION_MOVE
import android.view.MotionEvent.ACTION_POINTER_DOWN
import android.view.MotionEvent.ACTION_POINTER_UP
import android.view.MotionEvent.ACTION_UP
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TouchTest {
    private val sink = RecordingSink()
    private fun s(action: Int, time: Long, vararg f: Finger, index: Int = 0) = TouchSample(action, index, f.toList(), time)
    private fun one(x: Float, y: Float) = Finger(0, x, y)

    @Test
    fun directTouchPassesEveryFingerWithFrames() {
        val p = DirectTouch()
        p.onTouch(s(ACTION_DOWN, 0, one(1f, 2f)), sink)
        p.onTouch(s(ACTION_POINTER_DOWN, 1, one(1f, 2f), Finger(5, 9f, 9f), index = 1), sink)
        p.onTouch(s(ACTION_MOVE, 2, one(2f, 2f), Finger(5, 8f, 9f)), sink)
        p.onTouch(s(ACTION_POINTER_UP, 3, one(2f, 2f), Finger(5, 8f, 9f), index = 0), sink)
        p.onTouch(s(ACTION_UP, 4, Finger(5, 8f, 9f)), sink)
        p.onTouch(s(ACTION_CANCEL, 5, one(0f, 0f)), sink)
        assertEquals(
            listOf("down 0 1,2", "frame", "down 5 9,9", "frame", "move 0 2,2", "move 5 8,9", "frame", "up 0", "frame", "up 5", "frame", "cancel"),
            sink.take(),
        )
    }

    @Test
    fun tabletTapClicksAndSmallJitterIsNoDrag() {
        val p = TabletTouch(slop = 10f, longPressMs = 500)
        p.onTouch(s(ACTION_DOWN, 0, one(100f, 100f)), sink)
        p.onTouch(s(ACTION_MOVE, 50, one(104f, 100f)), sink)
        p.onTouch(s(ACTION_UP, 100, one(104f, 100f)), sink)
        assertEquals(listOf("motion 100,100", "button 272 down", "button 272 up"), sink.take())
        assertNull(p.deadline)
    }

    @Test
    fun tabletDragHoldsTheLeftButton() {
        val p = TabletTouch(slop = 10f, longPressMs = 500)
        p.onTouch(s(ACTION_DOWN, 0, one(100f, 100f)), sink)
        p.onTouch(s(ACTION_MOVE, 50, one(130f, 100f)), sink)
        p.onTouch(s(ACTION_MOVE, 60, one(140f, 110f)), sink)
        p.onTouch(s(ACTION_UP, 70, one(150f, 110f)), sink)
        assertEquals(
            listOf("motion 100,100", "button 272 down", "motion 130,100", "motion 140,110", "motion 150,110", "button 272 up"),
            sink.take(),
        )
    }

    @Test
    fun tabletLongPressRightClicksOnce() {
        val p = TabletTouch(slop = 10f, longPressMs = 500)
        p.onTouch(s(ACTION_DOWN, 1000, one(100f, 100f)), sink)
        assertEquals(1500L, p.deadline)
        p.onDeadline(1500, sink)
        p.onTouch(s(ACTION_UP, 1600, one(100f, 100f)), sink)
        assertEquals(listOf("motion 100,100", "button 273 down", "button 273 up"), sink.take())
    }

    @Test
    fun tabletTwoFingersScrollWithTheContent() {
        val p = TabletTouch(slop = 10f, longPressMs = 500)
        p.onTouch(s(ACTION_DOWN, 0, one(100f, 100f)), sink)
        p.onTouch(s(ACTION_POINTER_DOWN, 10, one(100f, 100f), Finger(1, 200f, 100f), index = 1), sink)
        p.onTouch(s(ACTION_MOVE, 20, one(100f, 80f), Finger(1, 200f, 80f)), sink)
        p.onTouch(s(ACTION_POINTER_UP, 30, one(100f, 80f), Finger(1, 200f, 80f), index = 1), sink)
        p.onTouch(s(ACTION_MOVE, 40, one(100f, 70f)), sink)
        p.onTouch(s(ACTION_UP, 50, one(100f, 70f)), sink)
        assertEquals(listOf("motion 100,100", "axis 0,20 v120 0,0 src 1", "axis 0,0 v120 0,0 src 1"), sink.take())
        assertNull(p.deadline)
    }

    @Test
    fun touchpadMovesRelativelyWithinTheOutput() {
        val p = TouchpadTouch(slop = 10f, width = 1000f, height = 800f)
        p.onTouch(s(ACTION_DOWN, 0, one(10f, 10f)), sink)
        p.onTouch(s(ACTION_MOVE, 10, one(60f, 30f)), sink)
        p.onTouch(s(ACTION_MOVE, 20, one(2000f, 30f)), sink)
        p.onTouch(s(ACTION_UP, 400, one(2000f, 30f)), sink)
        assertEquals(listOf("motion 500,400 sw", "motion 550,420 sw", "motion 999,420 sw"), sink.take())
        assertNull(p.deadline)
    }

    @Test
    fun touchpadTapClicksAfterTheReleaseDelay() {
        val p = TouchpadTouch(slop = 10f, width = 1000f, height = 800f)
        p.onTouch(s(ACTION_DOWN, 0, one(10f, 10f)), sink)
        p.onTouch(s(ACTION_UP, 80, one(12f, 10f)), sink)
        assertEquals(260L, p.deadline)
        p.onDeadline(260, sink)
        assertEquals(listOf("motion 500,400 sw", "button 272 down", "button 272 up"), sink.take())
    }

    @Test
    fun touchpadTapThenTouchDrags() {
        val p = TouchpadTouch(slop = 10f, width = 1000f, height = 800f)
        p.onTouch(s(ACTION_DOWN, 0, one(10f, 10f)), sink)
        p.onTouch(s(ACTION_UP, 80, one(10f, 10f)), sink)
        p.onTouch(s(ACTION_DOWN, 150, one(10f, 10f)), sink)
        assertNull(p.deadline)
        p.onTouch(s(ACTION_MOVE, 200, one(30f, 10f)), sink)
        p.onTouch(s(ACTION_UP, 900, one(30f, 10f)), sink)
        assertEquals(
            listOf("motion 500,400 sw", "button 272 down", "motion 500,400 sw", "motion 520,400 sw", "button 272 up"),
            sink.take(),
        )
    }

    @Test
    fun touchpadTwoFingerTapRightClicksAndTwoFingerMoveScrolls() {
        val p = TouchpadTouch(slop = 10f, width = 1000f, height = 800f)
        p.onTouch(s(ACTION_DOWN, 0, one(10f, 10f)), sink)
        p.onTouch(s(ACTION_POINTER_DOWN, 20, one(10f, 10f), Finger(1, 50f, 10f), index = 1), sink)
        p.onTouch(s(ACTION_POINTER_UP, 100, one(10f, 10f), Finger(1, 50f, 10f), index = 1), sink)
        p.onTouch(s(ACTION_UP, 120, one(10f, 10f)), sink)
        assertEquals(listOf("motion 500,400 sw", "button 273 down", "button 273 up"), sink.take())

        p.onTouch(s(ACTION_DOWN, 1000, one(10f, 100f)), sink)
        p.onTouch(s(ACTION_POINTER_DOWN, 1010, one(10f, 100f), Finger(1, 50f, 100f), index = 1), sink)
        p.onTouch(s(ACTION_MOVE, 1020, one(10f, 60f), Finger(1, 50f, 60f)), sink)
        p.onTouch(s(ACTION_POINTER_UP, 1030, one(10f, 60f), Finger(1, 50f, 60f), index = 1), sink)
        p.onTouch(s(ACTION_UP, 1040, one(10f, 60f)), sink)
        assertEquals(listOf("motion 500,400 sw", "axis 0,40 v120 0,0 src 1", "axis 0,0 v120 0,0 src 1"), sink.take())
    }
}
