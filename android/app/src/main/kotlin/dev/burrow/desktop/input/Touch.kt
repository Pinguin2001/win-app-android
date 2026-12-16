package dev.burrow.desktop.input

import android.view.MotionEvent
import dev.burrow.jni.InputSink
import kotlin.math.hypot

/** One finger of a [TouchSample]: Android pointer id and position in physical pixels. */
data class Finger(val id: Int, val x: Float, val y: Float)

/**
 * One touchscreen `MotionEvent` (or one historical sample of it, as an `ACTION_MOVE`):
 * [action] is the masked action, [index] the index in [fingers] it refers to.
 */
data class TouchSample(val action: Int, val index: Int, val fingers: List<Finger>, val time: Long)

/** The touch modes of SPEC §6.8, chosen per session (overlay menu later). */
enum class TouchMode(val label: String) {
    /** Mouse emulation at the finger, long-press = right click. Default for Desktop on tablets. */
    TABLET("Tablet"),
    /** `wl_touch` passthrough, multi-touch. Default for Plasma Mobile. */
    DIRECT("Direct touch"),
    /** Relative pointer with a host-drawn cursor, taps click. Default for Desktop on phones. */
    TOUCHPAD("Touchpad"),
}

/**
 * Turns touchscreen input into seat events for one [TouchMode]. Time-based gestures
 * (long-press, the release of a tap) use [deadline]: the caller runs [onDeadline] at that
 * `uptimeMillis` unless another event came first.
 */
interface TouchProcessor {
    fun onTouch(s: TouchSample, sink: InputSink)
    val deadline: Long?
    fun onDeadline(now: Long, sink: InputSink)
}

/** Direct touch: every finger is a `wl_touch` point, Android pointer id = touch id. */
class DirectTouch : TouchProcessor {
    override val deadline: Long? get() = null
    override fun onDeadline(now: Long, sink: InputSink) {}

    override fun onTouch(s: TouchSample, sink: InputSink) {
        val t = wlTime(s.time)
        when (s.action) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> s.fingers[s.index].let { sink.touchDown(it.id, it.x, it.y, t) }
            MotionEvent.ACTION_MOVE -> s.fingers.forEach { sink.touchMotion(it.id, it.x, it.y, t) }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> sink.touchUp(s.fingers[s.index].id, t)
            MotionEvent.ACTION_CANCEL -> {
                sink.touchCancel()
                return
            }
            else -> return
        }
        sink.touchFrame()
    }
}

private fun centroid(fingers: List<Finger>): Pair<Float, Float> =
    fingers.map { it.x }.average().toFloat() to fingers.map { it.y }.average().toFloat()

/**
 * Tablet mode: the pointer goes where the finger is. A tap clicks; moving past [slop] physical
 * pixels (`ViewConfiguration` touch slop) drags
 * with the left button; holding still for [longPressMs] right-clicks; two fingers scroll
 * (natural direction: the content follows the fingers).
 */
class TabletTouch(private val slop: Float, private val longPressMs: Long) : TouchProcessor {
    private enum class State { IDLE, PENDING, DRAG, LONG_PRESSED, SCROLL }
    private var state = State.IDLE
    private var downX = 0f
    private var downY = 0f
    private var last: Pair<Float, Float> = 0f to 0f
    override var deadline: Long? = null
        private set

    override fun onTouch(s: TouchSample, sink: InputSink) {
        val t = wlTime(s.time)
        val f = s.fingers.getOrNull(s.index) ?: s.fingers.first()
        when (s.action) {
            MotionEvent.ACTION_DOWN -> {
                sink.motion(f.x, f.y, false, t)
                downX = f.x
                downY = f.y
                state = State.PENDING
                deadline = s.time + longPressMs
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                if (state == State.DRAG) sink.button(InputSink.BTN_LEFT, false, t)
                state = State.SCROLL
                deadline = null
                last = centroid(s.fingers)
            }
            MotionEvent.ACTION_MOVE -> when (state) {
                State.PENDING -> if (hypot(f.x - downX, f.y - downY) > slop) {
                    deadline = null
                    sink.button(InputSink.BTN_LEFT, true, t)
                    sink.motion(f.x, f.y, false, t)
                    state = State.DRAG
                }
                State.DRAG, State.LONG_PRESSED -> sink.motion(f.x, f.y, false, t)
                State.SCROLL -> if (s.fingers.size >= 2) {
                    val c = centroid(s.fingers)
                    sink.axis(-(c.first - last.first), -(c.second - last.second), 0, 0, InputSink.SCROLL_FINGER, t)
                    last = c
                }
                State.IDLE -> {}
            }
            MotionEvent.ACTION_POINTER_UP -> if (state == State.SCROLL) {
                // The remaining fingers' centroid jumps: restart from it.
                last = centroid(s.fingers.filterIndexed { i, _ -> i != s.index })
            }
            MotionEvent.ACTION_UP -> {
                when (state) {
                    State.PENDING -> {
                        sink.button(InputSink.BTN_LEFT, true, t)
                        sink.button(InputSink.BTN_LEFT, false, t)
                    }
                    State.DRAG -> {
                        sink.motion(f.x, f.y, false, t)
                        sink.button(InputSink.BTN_LEFT, false, t)
                    }
                    State.SCROLL -> sink.axis(0f, 0f, 0, 0, InputSink.SCROLL_FINGER, t)
                    else -> {}
                }
                state = State.IDLE
                deadline = null
            }
            MotionEvent.ACTION_CANCEL -> {
                if (state == State.DRAG) sink.button(InputSink.BTN_LEFT, false, t)
                state = State.IDLE
                deadline = null
            }
        }
    }

    override fun onDeadline(now: Long, sink: InputSink) {
        if (state != State.PENDING) return
        deadline = null
        val t = wlTime(now)
        sink.button(InputSink.BTN_RIGHT, true, t)
        sink.button(InputSink.BTN_RIGHT, false, t)
        state = State.LONG_PRESSED
    }
}

/**
 * Touchpad mode: the screen is a touchpad for a host-drawn cursor (motion carries the
 * software-cursor flag). One finger moves the cursor relatively; a tap clicks; two-finger tap
 * right-clicks; two fingers scroll; tap then touch again within [tapReleaseMs] drags.
 * The cursor stays inside [width]×[height].
 */
class TouchpadTouch(
    private val slop: Float,
    var width: Float,
    var height: Float,
    private val tapMs: Long = 200,
    private val tapReleaseMs: Long = 180,
) : TouchProcessor {
    var x = width / 2
        private set
    var y = height / 2
        private set
    private var last: Pair<Float, Float> = 0f to 0f
    private var downTime = 0L
    private var travelled = 0f
    private var maxFingers = 0
    /** A tap's button is still down, waiting to see whether a drag follows. */
    private var tapHeld = false
    private var dragging = false
    override var deadline: Long? = null
        private set

    /** A mouse moved the pointer: continue from there. */
    fun warp(toX: Float, toY: Float) {
        x = toX.coerceIn(0f, width - 1)
        y = toY.coerceIn(0f, height - 1)
    }

    /** Shows the cursor where it is (e.g. when the mode starts). */
    fun show(sink: InputSink, time: Long) = sink.motion(x, y, true, wlTime(time))

    override fun onTouch(s: TouchSample, sink: InputSink) {
        val t = wlTime(s.time)
        when (s.action) {
            MotionEvent.ACTION_DOWN -> {
                last = centroid(s.fingers)
                downTime = s.time
                travelled = 0f
                maxFingers = 1
                if (tapHeld) {
                    // Tap-and-drag: keep the button down until this finger lifts.
                    tapHeld = false
                    dragging = true
                    deadline = null
                }
                show(sink, s.time)
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                if (tapHeld) releaseTap(sink, t)
                maxFingers = maxOf(maxFingers, s.fingers.size)
                last = centroid(s.fingers)
            }
            MotionEvent.ACTION_MOVE -> {
                val c = centroid(s.fingers)
                val dx = c.first - last.first
                val dy = c.second - last.second
                last = c
                travelled += hypot(dx, dy)
                if (s.fingers.size >= 2) {
                    sink.axis(-dx, -dy, 0, 0, InputSink.SCROLL_FINGER, t)
                } else {
                    x = (x + dx).coerceIn(0f, width - 1)
                    y = (y + dy).coerceIn(0f, height - 1)
                    sink.motion(x, y, true, t)
                }
            }
            MotionEvent.ACTION_POINTER_UP -> last = centroid(s.fingers.filterIndexed { i, _ -> i != s.index })
            MotionEvent.ACTION_UP -> {
                val tap = travelled <= slop && s.time - downTime <= tapMs + if (maxFingers > 1) 50 else 0
                when {
                    dragging -> {
                        sink.button(InputSink.BTN_LEFT, false, t)
                        dragging = false
                    }
                    maxFingers >= 2 && tap -> {
                        sink.button(InputSink.BTN_RIGHT, true, t)
                        sink.button(InputSink.BTN_RIGHT, false, t)
                    }
                    maxFingers >= 2 -> sink.axis(0f, 0f, 0, 0, InputSink.SCROLL_FINGER, t)
                    tap -> {
                        sink.button(InputSink.BTN_LEFT, true, t)
                        tapHeld = true
                        deadline = s.time + tapReleaseMs
                    }
                }
            }
            MotionEvent.ACTION_CANCEL -> {
                if (tapHeld) releaseTap(sink, t)
                if (dragging) sink.button(InputSink.BTN_LEFT, false, t)
                dragging = false
            }
        }
    }

    private fun releaseTap(sink: InputSink, t: Int) {
        sink.button(InputSink.BTN_LEFT, false, t)
        tapHeld = false
        deadline = null
    }

    override fun onDeadline(now: Long, sink: InputSink) {
        if (tapHeld) releaseTap(sink, wlTime(now))
    }
}
