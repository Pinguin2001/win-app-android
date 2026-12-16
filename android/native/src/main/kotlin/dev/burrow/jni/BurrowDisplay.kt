package dev.burrow.jni

import android.view.Surface
import java.nio.ByteBuffer

/**
 * The host Wayland compositor (SPEC §6.6), running on its own native thread in
 * `libburrow_host.so` (Rust `burrow-android/src/display.rs`). Low-rate control calls only:
 * frames go straight from the compositor to `ASurfaceControl`, and input goes through the
 * shared [InputRing] (one [inputReady] per Android input batch).
 */
object BurrowDisplay {
    init {
        System.loadLibrary("burrow_host")
    }

    /**
     * Starts the compositor listening on the Unix socket [socket] (an absolute path in an
     * app-private directory) with an output of [width]×[height] physical pixels at [scale],
     * key repeat after [repeatDelayMs] at [repeatRate] keys/s, draining input from [ring]
     * (an [InputRing.buffer], kept alive by the native side until [stop]).
     * Returns a handle for the other calls. Throws if the socket cannot be bound.
     */
    @JvmStatic external fun start(
        socket: String, width: Int, height: Int, scale: Float, refreshHz: Float,
        repeatDelayMs: Int, repeatRate: Int, ring: ByteBuffer,
    ): Long

    /** Presents on [surface] from now on (`surfaceCreated`). Returns false if it cannot. */
    @JvmStatic external fun attach(handle: Long, surface: Surface): Boolean

    /** Stops using the current surface; returns once it is safe to destroy (`surfaceDestroyed`). */
    @JvmStatic external fun detach(handle: Long)

    /** New output size in physical pixels (`surfaceChanged`: rotation, freeform resize, DeX). */
    @JvmStatic external fun resize(handle: Long, width: Int, height: Int, scale: Float)

    /** Records were added to the input ring: wake the compositor thread. */
    @JvmStatic external fun inputReady(handle: Long)

    /** Switches the XKB layout (`de`, `us`, …); returns once clients have the keymap. */
    @JvmStatic external fun setKeyboardLayout(handle: Long, layout: String, variant: String): Boolean

    /** A new fd (caller owns it) that becomes readable when the cursor changed; -1 on error. */
    @JvmStatic external fun cursorEventFd(handle: Long): Int

    /** Moves the newest cursor into [buffer] ([CursorWire.allocate]); returns its kind ([CursorWire]). */
    @JvmStatic external fun takeCursor(handle: Long, buffer: ByteBuffer): Int

    /** Stops the compositor; connected clients lose their display. */
    @JvmStatic external fun stop(handle: Long)
}
