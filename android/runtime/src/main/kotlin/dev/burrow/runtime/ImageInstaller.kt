package dev.burrow.runtime

import android.content.Context
import dev.burrow.jni.BurrowNative
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.security.MessageDigest

/**
 * Installs rootfs images (SPEC §6.5) through the native extractor. M1: the bundled test image
 * of debug builds (`assets/test-rootfs-arm64.tar.zst`, built by `rootfs/build-test.sh`) and
 * archives already downloaded and verified ([installVerified]); the downloader lands next.
 */
class ImageInstaller(private val context: Context, private val paths: RuntimePaths, private val logs: LogBuffer) {

    fun hasBundledTestImage(): Boolean = TEST_IMAGE_ASSET in context.assets.list("").orEmpty()

    fun currentVersion(): String? = BurrowNative.currentImage(paths.imagesDir.path)

    /** Copies the bundled test image out of the APK and installs it as version `test-<sha>`. */
    suspend fun installBundledTestImage(onProgress: (Long) -> Unit = {}): String = withContext(Dispatchers.IO) {
        val tmp = File(context.cacheDir, "bundled-$TEST_IMAGE_ASSET")
        val digest = MessageDigest.getInstance("SHA-256")
        context.assets.open(TEST_IMAGE_ASSET).use { input ->
            tmp.outputStream().use { out ->
                val buf = ByteArray(1 shl 16)
                while (true) {
                    val n = input.read(buf)
                    if (n < 0) break
                    digest.update(buf, 0, n)
                    out.write(buf, 0, n)
                }
            }
        }
        val version = "test-" + digest.digest().take(6).joinToString("") { "%02x".format(it) }
        try {
            installVerified(tmp, version, onProgress)
        } finally {
            tmp.delete()
        }
        version
    }

    /** Installs an archive whose hash was already checked against a signed manifest. */
    suspend fun installVerified(archive: File, version: String, onProgress: (Long) -> Unit = {}) = withContext(Dispatchers.IO) {
        logs.append(LogSource.RUNTIME, "installing image $version from ${archive.name} (${archive.length() / 1024} KiB)")
        val t0 = System.nanoTime()
        val stats = BurrowNative.installRootfs(archive.path, paths.imagesDir.path, version) { onProgress(it) }
        val removed = BurrowNative.removeStaleImages(paths.imagesDir.path)
        logs.append(LogSource.RUNTIME, "installed $version in ${(System.nanoTime() - t0) / 1_000_000} ms: $stats; removed $removed stale")
    }

    companion object {
        const val TEST_IMAGE_ASSET = "test-rootfs-arm64.tar.zst"
    }
}
