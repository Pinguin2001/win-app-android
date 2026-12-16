package dev.burrow.jni

import android.view.Surface

/**
 * The host Wayland compositor (SPEC §6.6), running on its own native thread in
 * `libburrow_host.so` (Rust `burrow-android/src/display.rs`). Low-rate control calls only;
 * frames go straight from the compositor to `ASurfaceControl`.
 */
object BurrowDisplay {
    init {
        System.loadLibrary("burrow_host")
    }

    /**
     * Starts the compositor listening on the Unix socket [socket] (an absolute path in an
     * app-private directory) with an output of [width]×[height] physical pixels at [scale].
     * Returns a handle for the other calls. Throws if the socket cannot be bound.
     */
    @JvmStatic external fun start(socket: String, width: Int, height: Int, scale: Float, refreshHz: Float): Long

    /** Presents on [surface] from now on (`surfaceCreated`). Returns false if it cannot. */
    @JvmStatic external fun attach(handle: Long, surface: Surface): Boolean

    /** Stops using the current surface; returns once it is safe to destroy (`surfaceDestroyed`). */
    @JvmStatic external fun detach(handle: Long)

    /** New output size in physical pixels (`surfaceChanged`: rotation, freeform resize, DeX). */
    @JvmStatic external fun resize(handle: Long, width: Int, height: Int, scale: Float)

    /** Stops the compositor; connected clients lose their display. */
    @JvmStatic external fun stop(handle: Long)
}
