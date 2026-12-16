package dev.burrow.jni

import java.lang.invoke.VarHandle
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** Where translated Android input goes: the compositor's seat, in physical pixels (SPEC §6.8). */
interface InputSink {
    /** A key by Linux evdev code. */
    fun key(evdev: Int, pressed: Boolean, time: Int)

    /** Absolute pointer position; [softwareCursor] when touch drives it (the host draws the cursor). */
    fun motion(x: Float, y: Float, softwareCursor: Boolean, time: Int)

    /** A Linux button code (`BTN_LEFT` = 0x110). */
    fun button(button: Int, pressed: Boolean, time: Int)

    /** Scroll by physical pixels; [v120x]/[v120y] wheel detents (120 per notch) for [SCROLL_WHEEL]. */
    fun axis(dx: Float, dy: Float, v120x: Int, v120y: Int, source: Int, time: Int)
    fun touchDown(id: Int, x: Float, y: Float, time: Int)
    fun touchMotion(id: Int, x: Float, y: Float, time: Int)
    fun touchUp(id: Int, time: Int)
    fun touchFrame()
    fun touchCancel()

    companion object {
        const val SCROLL_WHEEL = 0
        const val SCROLL_FINGER = 1
        const val SCROLL_CONTINUOUS = 2
        const val BTN_LEFT = 0x110
        const val BTN_RIGHT = 0x111
        const val BTN_MIDDLE = 0x112
        const val BTN_SIDE = 0x113
        const val BTN_EXTRA = 0x114
    }
}

/**
 * The producer side of the lock-free single-producer/single-consumer input ring the compositor
 * thread drains (SPEC §6.6 Threading; Rust `burrow-android/src/input.rs` has the layout). Only
 * the UI thread writes. Records are plain writes; publishing them is a release fence and then
 * the store of `tail`; the free space comes from the load of the consumer's `head` followed by
 * an acquire fence. (Aligned int accesses are single-copy atomic; Kotlin cannot call
 * VarHandle's signature-polymorphic accessors against the Android SDK, but the static fences
 * give the same ordering.)
 * Call [flush] after a batch: it reports whether the compositor needs a wake-up.
 */
class InputRing(val buffer: ByteBuffer = ByteBuffer.allocateDirect(BYTES)) : InputSink {
    private var tail = 0
    private var dropped = 0
    private var pending = false

    init {
        require(buffer.isDirect && buffer.capacity() >= BYTES) { "need a direct buffer of $BYTES bytes" }
        buffer.order(ByteOrder.LITTLE_ENDIAN)
        tail = buffer.getInt(TAIL)
    }

    /** Records lost because the ring was full (the compositor thread stalled). */
    val droppedCount get() = dropped

    /** True if records were written since the last call; the caller then wakes the compositor. */
    fun flush(): Boolean = pending.also { pending = false }

    private fun put(kind: Int, flags: Int, time: Int, a: Int = 0, b: Int = 0, x: Float = 0f, y: Float = 0f) {
        val head = buffer.getInt(HEAD)
        VarHandle.acquireFence()
        if (tail - head >= CAPACITY) {
            dropped++
            buffer.putInt(DROPPED, dropped)
            return
        }
        val o = HEADER + (tail and (CAPACITY - 1)) * RECORD
        buffer.putShort(o, kind.toShort())
        buffer.putShort(o + 2, flags.toShort())
        buffer.putInt(o + 4, time)
        buffer.putInt(o + 8, a)
        buffer.putInt(o + 12, b)
        buffer.putFloat(o + 16, x)
        buffer.putFloat(o + 20, y)
        tail++
        VarHandle.releaseFence()
        buffer.putInt(TAIL, tail)
        pending = true
    }

    override fun key(evdev: Int, pressed: Boolean, time: Int) = put(KEY, 0, time, evdev, if (pressed) 1 else 0)
    override fun motion(x: Float, y: Float, softwareCursor: Boolean, time: Int) =
        put(MOTION, if (softwareCursor) FLAG_SOFTWARE_CURSOR else 0, time, x = x, y = y)
    override fun button(button: Int, pressed: Boolean, time: Int) = put(BUTTON, 0, time, button, if (pressed) 1 else 0)
    override fun axis(dx: Float, dy: Float, v120x: Int, v120y: Int, source: Int, time: Int) =
        put(AXIS, source, time, v120x, v120y, dx, dy)
    override fun touchDown(id: Int, x: Float, y: Float, time: Int) = put(TOUCH_DOWN, 0, time, id, x = x, y = y)
    override fun touchMotion(id: Int, x: Float, y: Float, time: Int) = put(TOUCH_MOTION, 0, time, id, x = x, y = y)
    override fun touchUp(id: Int, time: Int) = put(TOUCH_UP, 0, time, id)
    override fun touchFrame() = put(TOUCH_FRAME, 0, 0)
    override fun touchCancel() = put(TOUCH_CANCEL, 0, 0)

    companion object {
        const val HEADER = 128
        const val RECORD = 32
        const val CAPACITY = 1024
        const val BYTES = HEADER + RECORD * CAPACITY
        const val TAIL = 0
        const val DROPPED = 4
        const val HEAD = 64

        const val KEY = 1
        const val MOTION = 2
        const val BUTTON = 3
        const val AXIS = 4
        const val TOUCH_DOWN = 5
        const val TOUCH_MOTION = 6
        const val TOUCH_UP = 7
        const val TOUCH_FRAME = 8
        const val TOUCH_CANCEL = 9
        const val FLAG_SOFTWARE_CURSOR = 1
    }
}
