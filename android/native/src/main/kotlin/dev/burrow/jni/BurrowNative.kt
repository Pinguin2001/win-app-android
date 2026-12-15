package dev.burrow.jni

/**
 * JNI surface of `libburrow_host.so` (Rust crate `burrow-android`). Low-rate calls only,
 * JSON in and out; the logic lives in `burrow-runtime`, which is unit-tested on desktop Linux.
 * Errors arrive as [RuntimeException]s with the Rust error message.
 */
object BurrowNative {
    init {
        System.loadLibrary("burrow_host")
    }

    /** Version of the native library. */
    @JvmStatic external fun version(): String

    /** `ProotSpec` JSON in, `HostCommand` JSON (`{"argv": [...], "env": {...}}`) out. */
    @JvmStatic external fun prootCommand(specJson: String): String

    /** Verifies the minisign [signature] of [manifest]; returns the manifest as JSON. */
    @JvmStatic external fun verifyManifest(manifest: ByteArray, signature: String, publicKey: String): String

    /** Size + SHA-256 check of a downloaded file against one manifest artifact (JSON). Throws on mismatch. */
    @JvmStatic external fun verifyArtifact(path: String, artifactJson: String)

    /**
     * Extracts [archive] to `imagesDir/version/rootfs` and switches `imagesDir/current`
     * atomically. Returns extraction statistics as JSON (`rootfs`, `files`, `elfFiles`, ...).
     */
    @JvmStatic external fun installRootfs(archive: String, imagesDir: String, version: String, progress: ProgressListener?): String

    /** The version `imagesDir/current` points at, or null. */
    @JvmStatic external fun currentImage(imagesDir: String): String?

    /** Deletes non-current versions and leftovers of interrupted installs. */
    @JvmStatic external fun removeStaleImages(imagesDir: String): Int
}

/** Called from native code during long operations (about every 4 MiB of input). */
fun interface ProgressListener {
    fun onProgress(bytes: Long)
}
