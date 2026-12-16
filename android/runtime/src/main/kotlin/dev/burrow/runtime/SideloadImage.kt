package dev.burrow.runtime

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import java.io.BufferedInputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.security.MessageDigest
import java.util.zip.ZipInputStream

/**
 * Dev images for debug builds (M3, the owner's choice: debug sideload). Takes what the person
 * picked in the file picker, either the zip GitHub Actions gives for the `rootfs-full-arm64`
 * artifact or a bare `rootfs-*.tar.zst`, and copies the tarball out while hashing it.
 *
 * A zip must vouch for its tarball: its `SHA256SUMS` (or `manifest.json`) names the tarball's
 * SHA-256, and a mismatch rejects it. A bare tarball has nothing to compare against; its hash is
 * returned so the caller logs it for the person to compare with the CI log. There is no
 * signature check here: release builds never offer this path (signed downloads only).
 */
object SideloadImage {
    class Result(val name: String, val sha256: String, val checkedAgainst: String?) {
        /** The installed version: the tarball's hash prefix, so the same file installs once. */
        val version get() = "dev-" + sha256.take(12)
    }

    private val TARBALL = Regex("""rootfs-[A-Za-z0-9._-]+\.tar\.zst""")

    fun extract(input: InputStream, dest: File, onProgress: (Long) -> Unit = {}): Result {
        val src = BufferedInputStream(input, 1 shl 16)
        src.mark(4)
        val magic = ByteArray(4).also { val n = src.readNBytes(it, 0, 4); if (n < 4) throw IOException("file is too short") }
        src.reset()
        return when {
            magic.contentEquals(ZIP) -> fromZip(src, dest, onProgress)
            magic.contentEquals(ZSTD) -> Result("(picked file)", copyHashing(src, dest, onProgress), null)
            else -> throw IOException("not a zip or .tar.zst file")
        }
    }

    private fun fromZip(src: InputStream, dest: File, onProgress: (Long) -> Unit): Result {
        var tarball: String? = null
        var sha: String? = null
        val sums = mutableMapOf<String, String>()
        val manifest = mutableMapOf<String, String>()
        ZipInputStream(src).use { zip ->
            while (true) {
                val entry = zip.nextEntry ?: break
                val name = entry.name.substringAfterLast('/')
                when {
                    entry.isDirectory -> {}
                    TARBALL.matches(name) -> {
                        if (tarball != null) throw IOException("zip holds two images: $tarball and $name")
                        tarball = name
                        sha = copyHashing(zip, dest, onProgress)
                    }
                    name == "SHA256SUMS" -> sums += parseSums(zip.readBytes().decodeToString())
                    name == "manifest.json" -> manifest += parseManifest(zip.readBytes().decodeToString())
                }
            }
        }
        val image = tarball ?: throw IOException("zip has no rootfs-*.tar.zst")
        val (expected, source) = sums[image]?.let { it to "SHA256SUMS" }
            ?: manifest[image]?.let { it to "manifest.json" }
            ?: run { dest.delete(); throw IOException("zip has no SHA256SUMS or manifest.json entry for $image") }
        if (!expected.equals(sha, ignoreCase = true)) {
            dest.delete()
            throw IOException("SHA-256 mismatch for $image: $source says $expected, the file is $sha")
        }
        return Result(image, sha!!, source)
    }

    internal fun parseSums(text: String): Map<String, String> = text.lineSequence()
        .mapNotNull { line -> Regex("""^([0-9a-fA-F]{64})\s+\*?(\S+)$""").find(line.trim())?.destructured }
        .associate { (hash, file) -> file.substringAfterLast('/') to hash.lowercase() }

    internal fun parseManifest(text: String): Map<String, String> = runCatching {
        Json.parseToJsonElement(text).jsonObject["artifacts"]!!.jsonArray.associate {
            val a = it.jsonObject
            a["name"]!!.jsonPrimitive.content to a["sha256"]!!.jsonPrimitive.content.lowercase()
        }
    }.getOrDefault(emptyMap())

    private fun copyHashing(input: InputStream, dest: File, onProgress: (Long) -> Unit): String {
        val digest = MessageDigest.getInstance("SHA-256")
        var done = 0L
        dest.outputStream().use { out ->
            val buf = ByteArray(1 shl 20)
            while (true) {
                val n = input.read(buf)
                if (n < 0) break
                digest.update(buf, 0, n)
                out.write(buf, 0, n)
                done += n
                onProgress(done)
            }
        }
        return digest.digest().joinToString("") { "%02x".format(it) }
    }

    private val ZIP = byteArrayOf(0x50, 0x4B, 0x03, 0x04)
    private val ZSTD = byteArrayOf(0x28, 0xB5.toByte(), 0x2F, 0xFD.toByte())
}
