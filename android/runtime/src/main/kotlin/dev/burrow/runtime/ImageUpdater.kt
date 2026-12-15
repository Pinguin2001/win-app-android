package dev.burrow.runtime

import dev.burrow.jni.BurrowNative
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import java.io.File

/** Mirror of Rust's `image::Manifest` (manifest.json, verified natively before parsing here). */
@Serializable
data class ImageManifest(
    val schema: Int,
    val version: String,
    val minAppVersion: Long,
    val debianSnapshot: String? = null,
    val artifacts: List<Artifact>,
) {
    @Serializable
    data class Artifact(val name: String, val kind: String, val size: Long, val sha256: String)

    fun rootfs(): Artifact = artifacts.firstOrNull { it.kind == "rootfs" } ?: error("manifest $version has no rootfs")
}

/** Verifies a manifest's signature and returns it as JSON; the app uses [NativeManifestVerifier]. */
fun interface ManifestVerifier {
    fun verify(manifest: ByteArray, signature: String): String
}

class NativeManifestVerifier(private val publicKey: String) : ManifestVerifier {
    override fun verify(manifest: ByteArray, signature: String) = BurrowNative.verifyManifest(manifest, signature, publicKey)
}

/**
 * Finds, downloads, verifies and installs image releases (SPEC §6.5). Trust order: the
 * manifest's minisign signature (public key compiled into the app) → each artifact's size and
 * SHA-256 → only then extraction.
 */
class ImageUpdater(
    private val baseUrl: String,
    private val verifier: ManifestVerifier,
    private val downloader: Downloader,
    private val downloadsDir: File,
    private val appVersion: Long,
    private val logs: LogBuffer,
    private val verifyArtifact: (File, ImageManifest.Artifact) -> Unit = { f, a ->
        BurrowNative.verifyArtifact(f.path, JSON.encodeToString(ImageManifest.Artifact.serializer(), a))
    },
    private val install: suspend (File, String, (Long) -> Unit) -> Unit,
) {
    class TooOldException(val manifest: ImageManifest, appVersion: Long) :
        IllegalStateException("image ${manifest.version} needs app version ${manifest.minAppVersion}, this is $appVersion")

    private fun url(name: String) = baseUrl.trimEnd('/') + "/" + name

    /** The latest release's verified manifest. Throws if the signature does not verify. */
    suspend fun latest(): ImageManifest {
        val bytes = downloader.fetchBytes(url(MANIFEST))
        val sig = downloader.fetchBytes(url("$MANIFEST.minisig"), limit = 4096).decodeToString()
        val m = JSON.decodeFromString(ImageManifest.serializer(), verifier.verify(bytes, sig))
        logs.append(LogSource.RUNTIME, "image ${m.version} available (snapshot ${m.debianSnapshot}), signature ok")
        if (m.minAppVersion > appVersion) throw TooOldException(m, appVersion)
        return m
    }

    /** Downloads (resuming if possible), verifies and installs [m]'s rootfs. */
    suspend fun downloadAndInstall(m: ImageManifest, onProgress: (Phase, Long, Long) -> Unit) {
        val a = m.rootfs()
        val file = File(downloadsDir, a.name)
        downloader.download(url(a.name), file, a.size) { done, total -> onProgress(Phase.DOWNLOAD, done, total) }
        onProgress(Phase.VERIFY, 0, a.size)
        try {
            verifyArtifact(file, a)
        } catch (e: Throwable) {
            file.delete() // corrupt or tampered: never keep it for a resume
            throw e
        }
        logs.append(LogSource.RUNTIME, "${a.name}: size and SHA-256 match the signed manifest")
        install(file, m.version) { onProgress(Phase.INSTALL, it, a.size) }
        file.delete()
    }

    enum class Phase { DOWNLOAD, VERIFY, INSTALL }

    companion object {
        const val MANIFEST = "manifest.json"
        private val JSON = Json { ignoreUnknownKeys = true }
    }
}
