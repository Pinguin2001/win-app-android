package dev.burrow.jni

import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * The cursor as `BurrowDisplay.takeCursor` writes it (Rust `burrow-android/src/cursor_wire.rs`):
 * eight little-endian ints (kind, buffer width, height, on-screen width, height, hotspot x, y,
 * name length), the shape name at 32, RGBA premultiplied pixels at [PIXELS].
 */
sealed interface CursorFrame {
    data object Hidden : CursorFrame
    data class Named(val name: String) : CursorFrame
    /** [pixels] is a view of the RGBA bytes, valid until the next `takeCursor`. */
    class Image(
        val width: Int,
        val height: Int,
        val sizeW: Int,
        val sizeH: Int,
        val hotX: Int,
        val hotY: Int,
        val pixels: ByteBuffer,
    ) : CursorFrame
}

object CursorWire {
    const val NONE = 0
    const val HIDDEN = 1
    const val NAMED = 2
    const val IMAGE = 3
    const val PIXELS = 128
    /** Room for the largest cursor the compositor hands over (512 × 512). */
    const val BYTES = PIXELS + 512 * 512 * 4

    fun allocate(): ByteBuffer = ByteBuffer.allocateDirect(BYTES).order(ByteOrder.LITTLE_ENDIAN)

    /** Decodes what `takeCursor` returned ([kind]) and wrote into [buffer]; null for [NONE]. */
    fun decode(kind: Int, buffer: ByteBuffer): CursorFrame? {
        val b = buffer.duplicate().order(ByteOrder.LITTLE_ENDIAN)
        return when (kind) {
            HIDDEN -> CursorFrame.Hidden
            NAMED -> {
                val n = b.getInt(28).coerceIn(0, PIXELS - 32)
                val bytes = ByteArray(n).also { b.position(32); b.get(it) }
                CursorFrame.Named(String(bytes, Charsets.UTF_8))
            }
            IMAGE -> {
                val w = b.getInt(4)
                val h = b.getInt(8)
                b.position(PIXELS).limit(PIXELS + w * h * 4)
                CursorFrame.Image(w, h, b.getInt(12), b.getInt(16), b.getInt(20), b.getInt(24), b.slice())
            }
            else -> null
        }
    }
}
