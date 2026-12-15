package dev.burrow.runtime

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import kotlin.coroutines.coroutineContext

/**
 * HTTPS downloads with range resume (SPEC §6.5). A partial download lives next to its
 * destination as `<name>.part` (plus the server's ETag in `<name>.etag`), so a download that
 * was paused, cancelled or killed with the app continues where it stopped.
 *
 * Integrity is not checked here: callers verify size and SHA-256 against a signed manifest.
 */
class Downloader(
    private val userAgent: String = "Burrow",
    private val connectTimeoutMs: Int = 20_000,
    private val readTimeoutMs: Int = 30_000,
    private val retries: Int = 4,
) {
    class HttpException(val code: Int, url: String) : IOException("HTTP $code for $url")

    /** Small files (manifest, signature): fetched whole, at most [limit] bytes. */
    suspend fun fetchBytes(url: String, limit: Int = 1 shl 20): ByteArray = withRetries {
        withContext(Dispatchers.IO) {
            val c = open(url)
            try {
                if (c.responseCode != 200) throw HttpException(c.responseCode, url)
                c.inputStream.use { input ->
                    val bytes = input.readNBytes(limit + 1)
                    if (bytes.size > limit) throw IOException("$url is larger than $limit bytes")
                    bytes
                }
            } finally {
                c.disconnect()
            }
        }
    }

    /**
     * Downloads [url] to [dest], resuming a previous partial download. [expectedSize] (from the
     * signed manifest) bounds the transfer; [onProgress] gets (bytes so far, total).
     */
    suspend fun download(url: String, dest: File, expectedSize: Long, onProgress: (Long, Long) -> Unit = { _, _ -> }): File {
        val part = File(dest.path + ".part")
        val etagFile = File(dest.path + ".etag")
        dest.parentFile?.mkdirs()
        withRetries {
            withContext(Dispatchers.IO) { transfer(url, part, etagFile, expectedSize, onProgress) }
        }
        if (part.length() != expectedSize) throw IOException("$url: got ${part.length()} bytes, expected $expectedSize")
        dest.delete()
        if (!part.renameTo(dest)) throw IOException("cannot move ${part.name} to ${dest.name}")
        etagFile.delete()
        return dest
    }

    private suspend fun transfer(url: String, part: File, etagFile: File, expected: Long, onProgress: (Long, Long) -> Unit) {
        var start = part.length()
        if (start > expected) {
            part.delete(); etagFile.delete(); start = 0
        }
        if (start == expected) return
        val etag = etagFile.takeIf { it.exists() }?.readText()?.trim()
        val c = open(url) {
            if (start > 0) {
                setRequestProperty("Range", "bytes=$start-")
                // Only resume if the file on the server is still the one we started.
                if (!etag.isNullOrEmpty()) setRequestProperty("If-Range", etag)
            }
        }
        try {
            val append = when (c.responseCode) {
                206 -> true
                200 -> false                  // no range support, or the file changed: start over
                416 -> { part.delete(); etagFile.delete(); throw IOException("range not satisfiable, restarting") }
                else -> throw HttpException(c.responseCode, url)
            }
            c.getHeaderField("ETag")?.let { etagFile.writeText(it) }
            var done = if (append) start else 0L
            FileOutputStream(part, append).use { out ->
                c.inputStream.use { input ->
                    val buf = ByteArray(1 shl 16)
                    var lastReport = 0L
                    while (true) {
                        coroutineContext.ensureActive()
                        val n = input.read(buf)
                        if (n < 0) break
                        if (done + n > expected) throw IOException("$url is larger than the manifest says ($expected bytes)")
                        out.write(buf, 0, n)
                        done += n
                        if (done - lastReport >= (1 shl 20) || done == expected) {
                            lastReport = done
                            onProgress(done, expected)
                        }
                    }
                }
            }
            if (done != expected) throw IOException("$url: connection ended at $done of $expected bytes")
        } finally {
            c.disconnect()
        }
    }

    private fun open(url: String, configure: HttpURLConnection.() -> Unit = {}): HttpURLConnection {
        val c = URL(url).openConnection() as HttpURLConnection
        c.connectTimeout = connectTimeoutMs
        c.readTimeout = readTimeoutMs
        c.instanceFollowRedirects = true // GitHub release assets redirect to their CDN.
        c.setRequestProperty("User-Agent", userAgent)
        c.setRequestProperty("Accept-Encoding", "identity")
        c.configure()
        return c
    }

    /** Retries I/O errors (not HTTP 4xx) with exponential backoff: 1, 2, 4, 8 s. */
    private suspend fun <T> withRetries(block: suspend () -> T): T {
        var attempt = 0
        while (true) {
            try {
                return block()
            } catch (e: IOException) {
                val permanent = e is HttpException && e.code in 400..499 && e.code != 408 && e.code != 429
                if (permanent || attempt >= retries) throw e
                delay(1000L shl attempt)
                attempt++
            }
        }
    }
}
