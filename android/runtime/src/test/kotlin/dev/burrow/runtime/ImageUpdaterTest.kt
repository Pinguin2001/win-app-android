package dev.burrow.runtime

import com.sun.net.httpserver.HttpServer
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.net.InetSocketAddress

class ImageUpdaterTest {
    @get:Rule val tmp = TemporaryFolder()
    private lateinit var server: HttpServer
    private val rootfs = ByteArray(200_000) { (it % 251).toByte() }
    private var manifest = """{"schema":1,"version":"20261215-base","minAppVersion":1,"debianSnapshot":"20261215T000000Z",
        "artifacts":[{"name":"rootfs-20261215-base-arm64.tar.zst","kind":"rootfs","size":${rootfs.size},"sha256":"x"}]}"""

    @Before
    fun start() {
        server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        fun route(path: String, body: () -> ByteArray) = server.createContext(path) { ex ->
            val b = body()
            ex.sendResponseHeaders(200, b.size.toLong())
            ex.responseBody.use { it.write(b) }
        }
        route("/rel/manifest.json") { manifest.toByteArray() }
        route("/rel/manifest.json.minisig") { "sig".toByteArray() }
        route("/rel/rootfs-20261215-base-arm64.tar.zst") { rootfs }
        server.start()
    }

    @After
    fun stop() = server.stop(0)

    private fun updater(
        appVersion: Long = 1,
        verifier: ManifestVerifier = ManifestVerifier { bytes, sig -> check(sig == "sig"); bytes.decodeToString() },
        verifyArtifact: (File, ImageManifest.Artifact) -> Unit = { f, a -> check(f.length() == a.size) },
        installed: MutableList<Pair<String, Long>> = mutableListOf(),
    ) = ImageUpdater(
        baseUrl = "http://127.0.0.1:${server.address.port}/rel/",
        verifier = verifier,
        downloader = Downloader(retries = 0),
        downloadsDir = tmp.newFolder(),
        appVersion = appVersion,
        logs = LogBuffer(),
        verifyArtifact = verifyArtifact,
        install = { file, version, _ -> installed += version to file.length() },
    )

    @Test
    fun downloadsVerifiesAndInstalls() = runBlocking {
        val installed = mutableListOf<Pair<String, Long>>()
        val u = updater(installed = installed)
        val m = u.latest()
        assertEquals("20261215-base", m.version)
        val phases = mutableListOf<ImageUpdater.Phase>()
        u.downloadAndInstall(m) { p, _, _ -> if (phases.lastOrNull() != p) phases += p }
        assertEquals(listOf("20261215-base" to rootfs.size.toLong()), installed)
        assertEquals(listOf(ImageUpdater.Phase.DOWNLOAD, ImageUpdater.Phase.VERIFY), phases.take(2))
    }

    @Test
    fun aBadSignatureStopsEverything() {
        val u = updater(verifier = { _, _ -> throw RuntimeException("manifest signature does not verify") })
        assertThrows(RuntimeException::class.java) { runBlocking { u.latest() } }
    }

    @Test
    fun aTooNewImageIsRefused() {
        manifest = manifest.replace("\"minAppVersion\":1", "\"minAppVersion\":99")
        val e = assertThrows(ImageUpdater.TooOldException::class.java) { runBlocking { updater(appVersion = 3).latest() } }
        assertTrue(e.message!!.contains("needs app version 99"))
    }

    @Test
    fun aHashMismatchDeletesTheFileAndInstallsNothing() = runBlocking {
        val installed = mutableListOf<Pair<String, Long>>()
        val dir = tmp.newFolder()
        val u = ImageUpdater(
            baseUrl = "http://127.0.0.1:${server.address.port}/rel/",
            verifier = { b, _ -> b.decodeToString() },
            downloader = Downloader(retries = 0),
            downloadsDir = dir,
            appVersion = 1,
            logs = LogBuffer(),
            verifyArtifact = { _, _ -> throw RuntimeException("sha256 mismatch") },
            install = { f, v, _ -> installed += v to f.length() },
        )
        val m = u.latest()
        assertThrows(RuntimeException::class.java) { runBlocking { u.downloadAndInstall(m) { _, _, _ -> } } }
        assertTrue(installed.isEmpty())
        assertFalse(File(dir, m.rootfs().name).exists())
    }
}
