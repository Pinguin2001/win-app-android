package dev.burrow.runtime

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.security.MessageDigest
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

class SideloadImageTest {
    @get:Rule val tmp = TemporaryFolder()

    private val tarball = byteArrayOf(0x28, 0xB5.toByte(), 0x2F, 0xFD.toByte()) + ByteArray(300_000) { (it * 7).toByte() }
    private val sha = MessageDigest.getInstance("SHA-256").digest(tarball).joinToString("") { "%02x".format(it) }
    private val name = "rootfs-20261215-full-arm64.tar.zst"

    /** Like the GitHub Actions artifact: deflated entries with data descriptors, files at the root. */
    private fun zip(vararg entries: Pair<String, ByteArray>): ByteArray {
        val out = ByteArrayOutputStream()
        ZipOutputStream(out).use { z ->
            for ((n, data) in entries) {
                z.putNextEntry(ZipEntry(n)); z.write(data); z.closeEntry()
            }
        }
        return out.toByteArray()
    }

    private fun extract(bytes: ByteArray) = tmp.root.resolve("out.tar.zst").let { dest ->
        SideloadImage.extract(ByteArrayInputStream(bytes), dest) to dest
    }

    private fun assertFails(bytes: ByteArray, message: String) {
        val dest = tmp.root.resolve("out.tar.zst")
        try {
            SideloadImage.extract(ByteArrayInputStream(bytes), dest)
            throw AssertionError("expected a failure containing \"$message\"")
        } catch (e: IOException) {
            assertTrue(e.message, e.message!!.contains(message))
        }
    }

    @Test fun artifactZipWithSha256SumsIsCheckedAndCopied() {
        val (r, dest) = extract(zip("manifest.json" to "{}".toByteArray(), name to tarball, "SHA256SUMS" to "$sha  $name\n".toByteArray()))
        assertEquals(name, r.name)
        assertEquals(sha, r.sha256)
        assertEquals("SHA256SUMS", r.checkedAgainst)
        assertEquals("dev-" + sha.take(12), r.version)
        assertArrayEquals(tarball, dest.readBytes())
    }

    @Test fun manifestJsonIsTheFallback() {
        val manifest = """{"schema":1,"artifacts":[{"name":"$name","kind":"rootfs","size":${tarball.size},"sha256":"${sha.uppercase()}"}]}"""
        val (r, _) = extract(zip(name to tarball, "manifest.json" to manifest.toByteArray()))
        assertEquals("manifest.json", r.checkedAgainst)
    }

    @Test fun mismatchIsRejectedAndTheCopyDeleted() {
        val wrong = "0".repeat(64)
        assertFails(zip(name to tarball, "SHA256SUMS" to "$wrong  $name\n".toByteArray()), "mismatch")
        assertFalse(tmp.root.resolve("out.tar.zst").exists())
    }

    @Test fun zipWithoutAHashIsRejected() = assertFails(zip(name to tarball), "no SHA256SUMS")

    @Test fun zipWithoutAnImageIsRejected() = assertFails(zip("SHA256SUMS" to "$sha  $name\n".toByteArray()), "no rootfs")

    @Test fun bareTarballIsCopiedWithItsHash() {
        val (r, dest) = extract(tarball)
        assertEquals(sha, r.sha256)
        assertNull(r.checkedAgainst)
        assertArrayEquals(tarball, dest.readBytes())
    }

    @Test fun otherFilesAreRejected() = assertFails("hello world".toByteArray(), "not a zip")

    @Test fun sumsAcceptBinaryMarkerAndPaths() {
        assertEquals(mapOf(name to sha), SideloadImage.parseSums("${sha.uppercase()} *out/rootfs/$name\n\ngarbage\n"))
    }
}
