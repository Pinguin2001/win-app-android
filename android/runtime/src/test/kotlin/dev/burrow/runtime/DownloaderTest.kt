package dev.burrow.runtime

import com.sun.net.httpserver.HttpExchange
import com.sun.net.httpserver.HttpServer
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.io.IOException
import java.net.InetSocketAddress
import java.security.MessageDigest
import java.util.concurrent.atomic.AtomicInteger
import kotlin.random.Random

/** Test-only HTTP server on 127.0.0.1 (the app itself never listens on anything). */
class DownloaderTest {
    @get:Rule val tmp = TemporaryFolder()
    private lateinit var server: HttpServer
    private val body = Random(7).nextBytes(3 * 1024 * 1024 + 123)
    private var etag = "\"v1\""
    private var cutAfter = -1                 // close the connection after this many bytes (once)
    private var honourRanges = true
    private val requests = AtomicInteger()
    private val ranges = mutableListOf<String?>()

    @Before
    fun start() {
        server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        server.createContext("/file") { ex -> serve(ex) }
        server.createContext("/missing") { ex -> ex.sendResponseHeaders(404, -1); ex.close() }
        server.start()
    }

    @After
    fun stop() = server.stop(0)

    private fun url(path: String) = "http://127.0.0.1:${server.address.port}$path"

    private fun serve(ex: HttpExchange) {
        requests.incrementAndGet()
        val range = ex.requestHeaders.getFirst("Range")
        synchronized(ranges) { ranges += range }
        val ifRange = ex.requestHeaders.getFirst("If-Range")
        var start = 0
        if (honourRanges && range != null && (ifRange == null || ifRange == etag)) {
            start = range.removePrefix("bytes=").substringBefore('-').toInt()
        }
        ex.responseHeaders.add("ETag", etag)
        val slice = body.copyOfRange(start, body.size)
        if (start > 0) {
            ex.responseHeaders.add("Content-Range", "bytes $start-${body.size - 1}/${body.size}")
            ex.sendResponseHeaders(206, slice.size.toLong())
        } else {
            ex.sendResponseHeaders(200, slice.size.toLong())
        }
        ex.responseBody.use { out ->
            if (cutAfter in 0 until slice.size) {
                out.write(slice, 0, cutAfter)
                cutAfter = -1
                out.flush()
                ex.close() // abort mid-transfer
                return
            }
            out.write(slice)
        }
    }

    private fun sha(b: ByteArray) = MessageDigest.getInstance("SHA-256").digest(b).joinToString("") { "%02x".format(it) }
    private val fast = Downloader(retries = 2)

    @Test
    fun downloadsWhole() = runBlocking {
        val dest = File(tmp.root, "a.bin")
        var last = 0L
        fast.download(url("/file"), dest, body.size.toLong()) { done, _ -> last = done }
        assertArrayEquals(body, dest.readBytes())
        assertEquals(body.size.toLong(), last)
        assertFalse(File(dest.path + ".part").exists())
    }

    @Test
    fun resumesAfterAnInterruptedTransfer() = runBlocking {
        cutAfter = 1_000_000
        val dest = File(tmp.root, "b.bin")
        fast.download(url("/file"), dest, body.size.toLong())
        assertEquals(sha(body), sha(dest.readBytes()))
        assertEquals(2, requests.get())
        assertEquals(listOf(null, "bytes=1000000-"), ranges)
    }

    @Test
    fun resumesAPartialFileFromAnEarlierRun() = runBlocking {
        val dest = File(tmp.root, "c.bin")
        File(dest.path + ".part").writeBytes(body.copyOfRange(0, 500_000))
        File(dest.path + ".etag").writeText(etag)
        fast.download(url("/file"), dest, body.size.toLong())
        assertArrayEquals(body, dest.readBytes())
        assertEquals(listOf<String?>("bytes=500000-"), ranges)
    }

    @Test
    fun restartsWhenTheServerFileChanged() = runBlocking {
        val dest = File(tmp.root, "d.bin")
        File(dest.path + ".part").writeBytes(ByteArray(500_000) { 1 }) // bytes of an older file
        File(dest.path + ".etag").writeText("\"old\"")
        fast.download(url("/file"), dest, body.size.toLong())
        assertArrayEquals(body, dest.readBytes())
    }

    @Test
    fun restartsWhenRangesAreIgnored() = runBlocking {
        honourRanges = false
        val dest = File(tmp.root, "e.bin")
        File(dest.path + ".part").writeBytes(body.copyOfRange(0, 500_000))
        fast.download(url("/file"), dest, body.size.toLong())
        assertArrayEquals(body, dest.readBytes())
    }

    @Test
    fun rejectsABodyLargerThanTheManifestSays() {
        val dest = File(tmp.root, "f.bin")
        val e = assertThrows(IOException::class.java) { runBlocking { Downloader(retries = 0).download(url("/file"), dest, 1000) } }
        assertTrue(e.message!!.contains("larger than the manifest"))
        assertFalse(dest.exists())
    }

    @Test
    fun clientErrorsAreNotRetried() {
        val e = assertThrows(Downloader.HttpException::class.java) { runBlocking { fast.fetchBytes(url("/missing")) } }
        assertEquals(404, e.code)
    }
}
